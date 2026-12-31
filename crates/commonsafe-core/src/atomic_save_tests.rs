use super::*;

use std::{
    fs,
    os::unix::{
        fs::{symlink, PermissionsExt},
        process::ExitStatusExt,
    },
    process::Command,
    sync::mpsc,
    thread,
};

fn edited_fixture(password: &str) -> io::Result<Vec<u8>> {
    let mut vault = Vault::open(FIXTURE, MASTER)
        .map_err(|error| io::Error::other(format!("Open synthetic save fixture: {error:?}")))?;
    let id = vault
        .entries()
        .find(|(_, title)| title == "Interop")
        .ok_or_else(|| io::Error::other("Find synthetic fixture entry"))?
        .0;
    vault
        .change_password(id, password)
        .map_err(|error| io::Error::other(format!("Edit synthetic fixture: {error:?}")))?;
    vault
        .serialize(MASTER)
        .map_err(|error| io::Error::other(format!("Serialize synthetic fixture: {error:?}")))
}

struct TestWorkspace(Workspace);

impl TestWorkspace {
    fn new() -> io::Result<Self> {
        Ok(Self(Workspace::new()?))
    }
}

impl Drop for TestWorkspace {
    fn drop(&mut self) {
        crate::report_fixture_cleanup(fs::remove_dir_all(self.0.path()), module_path!());
    }
}

fn filenames(path: &Path, prefix: &str) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let name = entry.file_name();
        let text = name
            .to_str()
            .ok_or_else(|| io::Error::other("Synthetic fixture filename is not UTF-8"))?;
        if text.starts_with(prefix) {
            files.push(entry.path());
        }
    }
    Ok(files)
}

#[test]
fn workspace_initialization_reports_completed_cleanup() -> io::Result<()> {
    let mut created = None;
    let result = Workspace::initialize(|workspace| {
        created = Some(workspace.path().to_owned());
        Err(io::Error::other("fictional initialization error"))
    });
    let Err(failure) = result else {
        return Err(io::Error::other(
            "fixture initialization unexpectedly succeeded",
        ));
    };
    let created = created.ok_or_else(|| io::Error::other("fixture was not prepared"))?;
    assert!(!created.exists());
    assert_eq!(
        failure.to_string(),
        "workspace initialization failed (Other); cleanup completed"
    );
    Ok(())
}

#[test]
fn workspace_cleanup_report_preserves_primary_and_redacts_secondary() {
    let failure = InitializationFailure::with_cleanup(
        io::Error::from_raw_os_error(libc::ENOSPC),
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "fictional secondary diagnostic",
        )),
    );
    assert_eq!(failure.primary_kind(), io::ErrorKind::StorageFull);
    assert_eq!(
        format!("{failure:?}"),
        "workspace initialization failed (StorageFull); cleanup failed (PermissionDenied)"
    );
    assert_eq!(failure.into_primary().raw_os_error(), Some(libc::ENOSPC));
}

#[test]
fn saves_and_restores_the_encrypted_backup() -> io::Result<()> {
    let test = TestWorkspace(Workspace::new()?);
    let workspace = &test.0;
    let source = workspace.snapshot()?;
    let candidate = edited_fixture("synthetic-after")?;
    let backup = workspace
        .save(&source, &candidate, |_| Ok(()))
        .map_err(|error| io::Error::other(format!("Save synthetic fixture: {error:?}")))?;
    let edited = workspace.snapshot()?;
    let recovery = workspace.read(&backup)?;
    assert_eq!(edited.bytes, candidate);
    assert_eq!(recovery.bytes, FIXTURE);
    assert_ne!(edited.version.inode, source.version.inode);
    assert_eq!(
        fs::metadata(workspace.path())?.permissions().mode() & 0o777,
        0o700
    );
    for name in [VAULT, LOCK, &backup] {
        let metadata = workspace.open_regular(name)?.metadata()?;
        assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
        assert_eq!(metadata.dev(), source.version.device);
    }

    let edited_backup = workspace
        .save(&edited, &recovery.bytes, |_| Ok(()))
        .map_err(|error| io::Error::other(format!("Restore synthetic fixture: {error:?}")))?;
    let restored = workspace.snapshot()?;
    assert_eq!(restored.bytes, FIXTURE);
    Vault::open(&restored.bytes, MASTER).map_err(|error| {
        io::Error::other(format!("Reopen restored synthetic fixture: {error:?}"))
    })?;
    assert_eq!(workspace.read(&edited_backup)?.bytes, candidate);
    assert_eq!(workspace.read(&backup)?.bytes, FIXTURE);
    assert!(filenames(workspace.path(), "pending-")?.is_empty());
    Ok(())
}

#[test]
fn rejects_unreadable_stage_before_replacement() -> io::Result<()> {
    let test = TestWorkspace(Workspace::new()?);
    let workspace = &test.0;
    let source = workspace.snapshot()?;
    let mut candidate = edited_fixture("synthetic-after")?;
    candidate.pop();
    let failure = workspace
        .save(&source, &candidate, |_| Ok(()))
        .err()
        .ok_or_else(|| io::Error::other("Expected fictional save fixture to report an error"))?;
    assert_eq!(failure.phase, Phase::BeforeReplace);
    assert_eq!(failure.cause.kind(), io::ErrorKind::InvalidData);
    assert!(failure.pending.is_none() && failure.backup.is_none());
    assert_eq!(workspace.snapshot()?, source);
    assert!(filenames(workspace.path(), "pending-")?.is_empty());
    Ok(())
}

#[test]
fn write_backup_and_rename_failures_keep_the_original() -> io::Result<()> {
    for (point, errno) in [
        (Checkpoint::DuringStageWrite, libc::ENOSPC),
        (Checkpoint::DuringStageWrite, libc::EIO),
        (Checkpoint::DuringBackupWrite, libc::ENOSPC),
        (Checkpoint::Rename, libc::EACCES),
    ] {
        let test = TestWorkspace(Workspace::new()?);
        let workspace = &test.0;
        let source = workspace.snapshot()?;
        let candidate = edited_fixture("synthetic-after")?;
        let failure = workspace
            .save(&source, &candidate, |step| {
                if step == point {
                    return Err(io::Error::from_raw_os_error(errno));
                }
                Ok(())
            })
            .err()
            .ok_or_else(|| {
                io::Error::other("Expected fictional save fixture to report an error")
            })?;
        assert_eq!(failure.phase, Phase::BeforeReplace);
        assert_eq!(failure.cause.raw_os_error(), Some(errno));
        assert_eq!(workspace.snapshot()?, source);
        match failure.pending {
            Some(name) => assert_eq!(workspace.read(&name)?.bytes, candidate),
            None => assert!(filenames(workspace.path(), "pending-")?.is_empty()),
        }
        match failure.backup {
            Some(name) => assert_eq!(workspace.read(&name)?.bytes, FIXTURE),
            None => assert!(filenames(workspace.path(), "backup-")?.is_empty()),
        }
        assert_eq!(
            filenames(workspace.path(), "pending-")?.len(),
            usize::from(point != Checkpoint::DuringStageWrite)
        );
        assert_eq!(
            filenames(workspace.path(), "backup-")?.len(),
            usize::from(point == Checkpoint::Rename)
        );
    }
    Ok(())
}

#[test]
fn final_sync_failure_reports_that_replacement_already_happened() -> io::Result<()> {
    let test = TestWorkspace(Workspace::new()?);
    let workspace = &test.0;
    let source = workspace.snapshot()?;
    let candidate = edited_fixture("synthetic-after")?;
    let failure = workspace
        .save(&source, &candidate, |step| {
            if step == Checkpoint::BeforeFinalSync {
                return Err(io::Error::from_raw_os_error(libc::EIO));
            }
            Ok(())
        })
        .err()
        .ok_or_else(|| io::Error::other("Expected fictional save fixture to report an error"))?;
    assert_eq!(failure.phase, Phase::AfterReplace);
    assert!(failure.pending.is_none());
    assert_eq!(workspace.snapshot()?.bytes, candidate);
    assert_eq!(
        workspace
            .read(
                &failure
                    .backup
                    .ok_or_else(|| io::Error::other("Missing synthetic backup"))?
            )?
            .bytes,
        FIXTURE
    );
    Ok(())
}

#[test]
fn external_write_after_backup_leaves_both_edits_readable() -> io::Result<()> {
    let test = TestWorkspace(Workspace::new()?);
    let workspace = &test.0;
    let source = workspace.snapshot()?;
    let candidate = edited_fixture("synthetic-after")?;
    let external = edited_fixture("external-edit")?;
    let failure = workspace
        .save(&source, &candidate, |step| {
            if step == Checkpoint::BeforeReplace {
                fs::write(workspace.path().join("vault.kdbx"), &external)?;
            }
            Ok(())
        })
        .err()
        .ok_or_else(|| io::Error::other("Expected fictional save fixture to report an error"))?;
    assert_eq!(failure.phase, Phase::Conflict);
    let disk = workspace.snapshot()?;
    assert_eq!(disk.bytes, external);
    assert_eq!(disk.version.inode, source.version.inode);
    assert_eq!(
        workspace
            .read(
                &failure
                    .pending
                    .ok_or_else(|| io::Error::other("Missing synthetic pending save"))?
            )?
            .bytes,
        candidate
    );
    assert_eq!(
        workspace
            .read(
                &failure
                    .backup
                    .ok_or_else(|| io::Error::other("Missing synthetic backup"))?
            )?
            .bytes,
        FIXTURE
    );
    Vault::open(&disk.bytes, MASTER)
        .map_err(|error| io::Error::other(format!("Reopen synthetic fixture: {error:?}")))?;
    Ok(())
}

#[test]
fn identical_bytes_at_a_new_inode_are_a_conflict() -> io::Result<()> {
    let test = TestWorkspace(Workspace::new()?);
    let workspace = &test.0;
    let source = workspace.snapshot()?;
    let candidate = edited_fixture("synthetic-after")?;
    workspace.create_checked(c"external.kdbx", FIXTURE, || Ok(()))?;
    workspace.replace(c"external.kdbx", VAULT)?;
    let failure = workspace
        .save(&source, &candidate, |_| Ok(()))
        .err()
        .ok_or_else(|| io::Error::other("Expected fictional save fixture to report an error"))?;
    assert_eq!(failure.phase, Phase::Conflict);
    let disk = workspace.snapshot()?;
    assert_eq!(disk.bytes, source.bytes);
    assert_ne!(disk.version.inode, source.version.inode);
    assert_eq!(
        workspace
            .read(
                &failure
                    .pending
                    .ok_or_else(|| io::Error::other("Missing synthetic pending save"))?
            )?
            .bytes,
        candidate
    );
    Ok(())
}

#[test]
fn cooperating_concurrent_saves_cannot_commit_the_same_snapshot() -> io::Result<()> {
    let test = TestWorkspace(Workspace::new()?);
    let workspace = &test.0;
    let source = workspace.snapshot()?;
    let first = edited_fixture("first-edit")?;
    let second = edited_fixture("second-edit")?;

    thread::scope(|threads| -> io::Result<()> {
        let (holding, held) = mpsc::channel();
        let (release, resume) = mpsc::channel();
        let first_save = threads.spawn(|| {
            workspace.save(&source, &first, {
                move |step| {
                    if step == Checkpoint::Locked {
                        holding.send(()).map_err(io::Error::other)?;
                        resume.recv().map_err(io::Error::other)?;
                    }
                    Ok(())
                }
            })
        });
        held.recv().map_err(io::Error::other)?;
        let contender = workspace.open_regular(LOCK)?;
        let lock_attempt =
            // SAFETY: contender owns a live separate lock fd during this nonblocking probe; libc
            // does not assume ownership.
            check(unsafe { libc::flock(contender.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) });
        drop(contender);
        let second_save = threads.spawn(|| workspace.save(&source, &second, |_| Ok(())));
        release.send(()).map_err(io::Error::other)?;

        assert_eq!(
            lock_attempt
                .err()
                .ok_or_else(|| io::Error::other("Synthetic lock probe unexpectedly succeeded"))?
                .kind(),
            io::ErrorKind::WouldBlock
        );
        let first_result = match first_save.join() {
            Ok(result) => result,
            Err(_) => return Err(io::Error::other("First synthetic save worker panicked")),
        };
        assert!(first_result.is_ok());
        let second_result = match second_save.join() {
            Ok(result) => result,
            Err(_) => return Err(io::Error::other("Second synthetic save worker panicked")),
        };
        let failure = second_result
            .err()
            .ok_or_else(|| io::Error::other("Second synthetic save unexpectedly succeeded"))?;
        assert_eq!(failure.phase, Phase::Conflict);
        assert_eq!(workspace.snapshot()?.bytes, first);
        assert_eq!(
            workspace
                .read(
                    &failure
                        .pending
                        .ok_or_else(|| io::Error::other("Missing synthetic pending save"))?
                )?
                .bytes,
            second
        );
        Ok(())
    })
}

#[test]
fn rejects_traversal_symlinks_and_hard_links() -> io::Result<()> {
    let test = TestWorkspace(Workspace::new()?);
    let workspace = &test.0;
    assert_eq!(
        workspace
            .create(c"../escape.kdbx")
            .err()
            .ok_or_else(|| io::Error::other(
                "Synthetic invalid-name refusal unexpectedly succeeded"
            ))?
            .kind(),
        io::ErrorKind::InvalidInput
    );
    assert_eq!(
        workspace
            .create(c"/escape.kdbx")
            .err()
            .ok_or_else(|| io::Error::other(
                "Synthetic invalid-name refusal unexpectedly succeeded"
            ))?
            .kind(),
        io::ErrorKind::InvalidInput
    );

    let path = workspace.path();
    let original = path.join("vault.kdbx");
    let other = path.join("moved.kdbx");
    let source = workspace.snapshot()?;
    fs::rename(&original, &other)?;
    symlink(&other, &original)?;

    // Exclusive creation must not overwrite or remove the symlink or its target.
    assert!(workspace.create_checked(VAULT, FIXTURE, || Ok(())).is_err());
    let candidate = edited_fixture("synthetic-after")?;
    let failure = workspace
        .save(&source, &candidate, |_| Ok(()))
        .err()
        .ok_or_else(|| io::Error::other("Synthetic save refusal unexpectedly succeeded"))?;
    assert_eq!(failure.phase, Phase::Conflict);
    assert!(fs::symlink_metadata(&original)?.is_symlink());
    assert_eq!(fs::read(&other)?, FIXTURE);
    assert_eq!(
        workspace
            .read(
                &failure
                    .pending
                    .ok_or_else(|| io::Error::other("Missing synthetic pending save"))?
            )?
            .bytes,
        candidate
    );

    fs::remove_file(&original)?;
    fs::hard_link(&other, &original)?;
    assert!(workspace.snapshot().is_err());
    assert_eq!(fs::read(&other)?, FIXTURE);
    Ok(())
}

#[test]
fn process_exits_before_replace_with_source_backup_and_pending_edit() -> io::Result<()> {
    const CHILD: &str = "COMMONSAFE_SYNTHETIC_INTERRUPT_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let test = TestWorkspace::new()?;
        let workspace = &test.0;
        let source = workspace.snapshot()?;
        let candidate = edited_fixture("crash-edit")?;
        let outcome = workspace.save(&source, &candidate, |step| {
            if step == Checkpoint::BeforeReplace {
                println!("WORKSPACE={}", workspace.path().display());
                io::stdout().flush()?;
                // Kill the child before any Rust or libc cleanup can run.
                // SAFETY: getpid takes no arguments and returns this fixture process ID.
                let pid = unsafe { libc::getpid() };
                // SAFETY: The target is this synthetic subprocess only; SIGKILL is a valid
                // signal and no user pointer is passed.
                check(unsafe { libc::kill(pid, libc::SIGKILL) })?;
                // Delivery can lag the syscall return. Never proceed to rename.
                loop {
                    thread::park();
                }
            }
            Ok(())
        });
        return match outcome {
            Ok(_) => Err(io::Error::other(
                "Synthetic interruption checkpoint was not reached",
            )),
            Err(failure) => Err(io::Error::other(format!(
                "Synthetic interruption fixture stopped in {:?}",
                failure.phase
            ))),
        };
    }

    let output = Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "atomic_save::tests::process_exits_before_replace_with_source_backup_and_pending_edit",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .output()?;
    assert_eq!(output.status.signal(), Some(libc::SIGKILL), "{output:?}");
    let readback = (|| -> io::Result<()> {
        let stdout = String::from_utf8(output.stdout)
            .map_err(|error| io::Error::other(error.utf8_error()))?;
        let path = PathBuf::from(
            stdout
                .lines()
                .find_map(|l| l.strip_prefix("WORKSPACE="))
                .ok_or_else(|| {
                    io::Error::other("Synthetic child fixture did not report its workspace")
                })?,
        );
        let dir = File::open(&path)?;
        let test = TestWorkspace(Workspace { path, dir });
        let workspace = &test.0;
        let source = workspace.snapshot()?;
        assert_eq!(source.bytes, FIXTURE);
        let [backup] =
            filenames(workspace.path(), "backup-")?
                .try_into()
                .map_err(|paths: Vec<PathBuf>| {
                    io::Error::other(format!(
                        "Expected one synthetic backup fixture, found {}",
                        paths.len()
                    ))
                })?;
        let [pending] = filenames(workspace.path(), "pending-")?
            .try_into()
            .map_err(|paths: Vec<PathBuf>| {
                io::Error::other(format!(
                    "Expected one synthetic pending fixture, found {}",
                    paths.len()
                ))
            })?;
        assert_eq!(fs::read(backup)?, FIXTURE);
        let pending_bytes = fs::read(pending)?;
        assert_ne!(pending_bytes, FIXTURE);
        Vault::open(&pending_bytes, MASTER).map_err(|error| {
            io::Error::other(format!("Open synthetic pending fixture: {error:?}"))
        })?;

        // The process exit released the advisory lock without any cleanup handler.
        workspace
            .save(&source, &pending_bytes, |_| Ok(()))
            .map_err(|error| {
                io::Error::other(format!("Save synthetic recovery fixture: {error:?}"))
            })?;
        assert_eq!(workspace.snapshot()?.bytes, pending_bytes);
        Ok(())
    })();
    assert!(
        readback.is_ok(),
        "Synthetic parent readback failed: {readback:?}"
    );
    Ok(())
}

#[test]
fn created_snapshot_publication_refuses_a_collision_and_preserves_previous_bytes() -> io::Result<()>
{
    let workspace = TestWorkspace(Workspace::empty()?);
    let target = c"previous.kdbx";
    let previous = edited_fixture("synthetic-previous")?;
    let candidate = edited_fixture("synthetic-next")?;
    workspace.0.write_record(
        &previous,
        || Ok(()),
        |staged, _| workspace.0.publish_new(staged, target),
    )?;
    let collision = workspace.0.write_record(
        &candidate,
        || Ok(()),
        |staged, _| workspace.0.publish_new(staged, target),
    );
    let collision = collision
        .err()
        .ok_or_else(|| io::Error::other("Expected a synthetic snapshot publication collision"))?;
    assert_eq!(collision.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(workspace.0.read(target)?.bytes, previous);
    assert!(filenames(workspace.0.path(), "sync-stage-")?.is_empty());
    Ok(())
}
