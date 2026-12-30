use super::*;
use crate::CancelCheck;
use std::path::PathBuf;

struct Restore {
    workspace: Uuid,
    session: u64,
    revision: u64,
    head: Committed,
    backup: Snapshot,
    destination: Uuid,
    attempted: bool,
}

impl Restore {
    fn begin(editor: &CreatedVault, session: u64) -> Option<Self> {
        if !editor.workspace.is_test_library()
            || !matches!(editor.access, Access::Editing(handle) if handle == session)
        {
            return None;
        }
        let head = editor.workspace.load().ok()?;
        if editor.latest.as_ref() != Some(&head) {
            return None;
        }
        let backup = editor.workspace.portable_backup(&head).ok()?;
        let revision = with_session_state(session, |live, closing| {
            let key = live.write_key()?;
            let stopped = || closing.load(Ordering::Acquire);
            let parsed = Vault::parse_bounded(&backup.bytes, key.clone(), stopped, true).ok()?;
            (parsed == live.db && !stopped())
                .then_some(live.app_owned_revision)
                .flatten()
        })?;
        Some(Self {
            workspace: editor.workspace.id(),
            session,
            revision,
            head,
            backup,
            destination: Uuid::new_v4(),
            attempted: false,
        })
    }

    fn apply(
        &mut self,
        editor: &CreatedVault,
        confirmed: bool,
        cancel: impl Fn() -> bool + std::panic::RefUnwindSafe,
        checkpoint: impl Fn(CreatedCheckpoint) -> io::Result<()> + std::panic::RefUnwindSafe,
    ) -> (Outcome, Option<PathBuf>) {
        if self.attempted
            || !confirmed
            || cancel()
            || !editor.workspace.is_test_library()
            || editor.workspace.id() != self.workspace
            || !matches!(editor.access, Access::Editing(handle) if handle == self.session)
            || editor.latest.as_ref() != Some(&self.head)
        {
            return (Outcome::Refused, None);
        }
        self.attempted = true;
        let published = std::sync::atomic::AtomicBool::new(false);
        let path = with_session_state(self.session, |live, closing| {
            let stopped = || closing.load(Ordering::Acquire) || cancel();
            if live.app_owned_revision != Some(self.revision) || stopped() {
                return None;
            }
            let key = live.write_key()?;
            let authenticate = |bytes: &[u8]| {
                Vault::parse_bounded(bytes, key.clone(), stopped, true)
                    .is_ok_and(|parsed| parsed == live.db && !stopped())
            };
            editor
                .workspace
                .restore_portable_backup(
                    &self.head,
                    &self.backup,
                    self.destination,
                    stopped,
                    authenticate,
                    |point| {
                        if point == CreatedCheckpoint::AfterPublish {
                            published.store(true, Ordering::Release);
                        }
                        checkpoint(point)
                    },
                )
                .ok()
        });
        match path {
            Some(path) => (Outcome::Verified, Some(path)),
            None if published.load(Ordering::Acquire) => (Outcome::Uncertain, None),
            None => (Outcome::Refused, None),
        }
    }
}

#[no_mangle]
pub extern "C" fn commonsafe_synthetic_restore_begin(
    editor: &CreatedVault,
    session: u64,
) -> *mut c_void {
    Restore::begin(editor, session).map_or(ptr::null_mut(), |restore| {
        Box::into_raw(Box::new(restore)).cast()
    })
}

#[no_mangle]
/// # Safety
/// Non-null handle is the sole owned pointer from restore_begin with no live borrows or
/// concurrent operations; close once, never reuse.
pub unsafe extern "C" fn commonsafe_synthetic_restore_close(handle: *mut c_void) {
    if !handle.is_null() {
        // SAFETY: Caller transfers sole ownership of the non-null Rust allocation returned by
        // restore_begin, after all borrows ended.
        drop(unsafe { Box::from_raw(handle.cast::<Restore>()) });
    }
}

#[no_mangle]
/// # Safety
/// Editor is live. Non-null handle points to a live aligned Restore exclusively borrowed
/// throughout, separate from editor/context. Callback context is live; path bytes are borrowed
/// only synchronously. Callbacks return normally without reentry or waiting on this operation.
pub unsafe extern "C" fn commonsafe_synthetic_restore_copy(
    editor: &CreatedVault,
    handle: *mut c_void,
    confirmed: i32,
    context: *mut c_void,
    cancel: Option<CancelCheck>,
    visit: Option<BytesVisitor>,
) -> i32 {
    // SAFETY: Caller retains exclusive access to a live aligned Restore object, disjoint from the
    // editor/context; null is rejected by as_mut.
    let (Some(restore), Some(visit)) = (unsafe { handle.cast::<Restore>().as_mut() }, visit) else {
        return Outcome::Refused as i32;
    };
    let (outcome, path) = restore.apply(
        editor,
        confirmed == 1,
        || cancel.is_some_and(|probe| probe(context) != 0),
        |_| Ok(()),
    );
    if let Some(path) = path {
        let bytes = path.as_os_str().as_encoded_bytes();
        visit(context, bytes.as_ptr(), bytes.len());
    }
    outcome as i32
}

#[cfg(test)]
mod tests {
    use super::super::spreadsheet_import::tests::FixtureResult;
    use super::*;
    use std::{fs, os::unix::fs::symlink, sync::atomic::AtomicBool};

    const PASSWORD: &str = "Fictional backup restore acceptance";

    struct Cleanup(PathBuf);

    impl Drop for Cleanup {
        fn drop(&mut self) {
            crate::report_fixture_cleanup(fs::remove_dir_all(&self.0), module_path!());
        }
    }

    fn saved_backup() -> std::io::Result<(CreatedVault, Arc<CreatedLibrary>, Cleanup)> {
        let library =
            Arc::new(CreatedLibrary::new_test().fixture("Create restore fixture library")?);
        let cleanup = Cleanup(PathBuf::from(format!(
            "/private/tmp/commonsafe-library-test.{}",
            library
                .test_id()
                .fixture("Read restore fixture library ID")?
        )));
        let mut source = CreatedVault::new_with(
            || CreatedStore::initialize_in_library(library.clone(), "Fictional restore"),
            PASSWORD,
        )
        .fixture("Create source fixture vault")?;
        assert_eq!(source.add("Fictional saved entry"), 0);
        source.save().fixture("Save original restore fixture")?;
        let mut review =
            Review::begin(&source, source.session()).fixture("Begin backup for restore fixture")?;
        assert_eq!(
            review.copy(&source, true, || false, |_| Ok(())),
            Outcome::Verified
        );
        Ok((source, library, cleanup))
    }

    #[test]
    fn portable_restore_refuses_substituted_backup_occupied_target_and_stale_head(
    ) -> std::io::Result<()> {
        let (source, library, _cleanup) = saved_backup()?;
        let mut review = Restore::begin(&source, source.session())
            .fixture("Begin occupied-destination fixture review")?;
        let target = source
            .workspace
            .path()
            .parent()
            .fixture("Find restore fixture root directory")?
            .join(format!("restore-{}", review.destination));
        symlink(source.workspace.path(), &target).fixture("Set up occupied fixture destination")?;
        assert_eq!(
            review.apply(&source, true, || false, |_| Ok(())).0,
            Outcome::Refused
        );
        assert!(fs::symlink_metadata(&target)
            .fixture("Inspect occupied fixture destination")?
            .is_symlink());
        fs::remove_file(target).fixture("Remove occupied fixture symlink")?;

        let mut review = Restore::begin(&source, source.session())
            .fixture("Begin substituted-backup fixture review")?;
        let original = source.workspace.path().join("portable-backup.kdbx");
        let replacement = original.with_extension("replacement");
        fs::copy(&original, &replacement).fixture("Copy fictional backup for replacement")?;
        fs::rename(&replacement, &original).fixture("Replace fictional backup file")?;
        assert_eq!(
            review.apply(&source, true, || false, |_| Ok(())).0,
            Outcome::Refused
        );

        let mut review = Restore::begin(&source, source.session())
            .fixture("Begin stale-head restore fixture review")?;
        let mut other = CreatedVault::open_store(
            CreatedStore::in_library(library, source.workspace.id())
                .fixture("Find competing restore fixture store")?,
            PASSWORD,
        )
        .fixture("Open competing restore fixture editor")?;
        other
            .save()
            .fixture("Save competing restore fixture generation")?;
        assert_eq!(
            review.apply(&source, true, || false, |_| Ok(())).0,
            Outcome::Refused
        );
        assert!(Restore::begin(&source, source.session()).is_none());
        Ok(())
    }

    #[test]
    fn portable_restore_distinguishes_cancel_from_uncertain_publication() -> std::io::Result<()> {
        let (source, library, _cleanup) = saved_backup()?;
        let original = source
            .workspace
            .load()
            .fixture("Read restore source head")?;
        let mut review = Restore::begin(&source, source.session())
            .fixture("Begin cancellable restore fixture review")?;
        let cancelled = AtomicBool::new(false);
        let target = source
            .workspace
            .path()
            .parent()
            .fixture("Find cancelled restore fixture root")?
            .join(format!("restore-{}", review.destination));
        assert_eq!(
            review
                .apply(
                    &source,
                    true,
                    || cancelled.load(Ordering::Acquire),
                    |point| {
                        if point == CreatedCheckpoint::StagedAndFlushed {
                            cancelled.store(true, Ordering::Release);
                        }
                        Ok(())
                    }
                )
                .0,
            Outcome::Refused
        );
        assert!(!target.join("restored.kdbx").exists());

        let mut review = Restore::begin(&source, source.session())
            .fixture("Begin uncertain restore fixture review")?;
        let target = source
            .workspace
            .path()
            .parent()
            .fixture("Find uncertain restore fixture root")?
            .join(format!("restore-{}", review.destination));
        let failure = |point| {
            if point == CreatedCheckpoint::AfterPublish {
                Err(io::Error::other("fictional directory sync failure"))
            } else {
                Ok(())
            }
        };
        assert_eq!(
            review.apply(&source, true, || false, failure),
            (Outcome::Uncertain, None)
        );
        assert_eq!(
            review.apply(&source, true, || false, failure),
            (Outcome::Refused, None)
        );
        assert_eq!(
            fs::read(target.join("restored.kdbx")).fixture("Read restored fictional snapshot")?,
            original.snapshot.bytes
        );
        assert_eq!(
            source
                .workspace
                .load()
                .fixture("Verify unchanged restore source head")?,
            original
        );
        assert_eq!(
            library
                .rows()
                .fixture("List restore fixture library rows")?
                .len(),
            1
        );
        Ok(())
    }
}
