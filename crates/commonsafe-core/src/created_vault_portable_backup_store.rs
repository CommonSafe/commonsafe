use super::*;

const BACKUP: &CStr = c"portable-backup.kdbx";

impl CreatedStore {
    fn backup_target_empty(&self) -> io::Result<()> {
        // Inspect the name itself. Broken symlinks and nonregular objects
        // still occupy the destination.
        let mut metadata = std::mem::MaybeUninit::<libc::stat>::uninit();
        // SAFETY: The directory descriptor remains open and BACKUP is a static NUL-terminated
        // single name; metadata is aligned writable stat storage. We never assume initialization
        // from the syscall.
        let status = unsafe {
            libc::fstatat(
                self.workspace.dir.as_raw_fd(),
                BACKUP.as_ptr(),
                metadata.as_mut_ptr(),
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if status == -1 && io::Error::last_os_error().kind() == io::ErrorKind::NotFound {
            return Ok(());
        }
        Err(invalid())
    }

    pub(crate) fn backup_available(&self, expected: &Committed) -> bool {
        self.is_test_library()
            && self
                .locked(|| {
                    if self.read_commit()? != *expected {
                        return Err(invalid());
                    }
                    self.backup_target_empty()
                })
                .is_ok()
    }

    pub(crate) fn copy_portable_backup(
        &self,
        expected: &Committed,
        cancelled: impl Fn() -> bool,
        authenticate: impl FnOnce(&[u8]) -> bool,
        checkpoint: impl Fn(CreatedCheckpoint) -> io::Result<()>,
    ) -> io::Result<()> {
        let library = self
            .library
            .as_ref()
            .filter(|_| self.is_test_library())
            .ok_or_else(invalid)?;
        self.locked(|| {
            let same_location = || {
                let held = self.workspace.dir.metadata()?;
                let actual = library.open_workspace(self.id)?.dir.metadata()?;
                if !private(&held, 0o700)
                    || (held.dev(), held.ino()) != (actual.dev(), actual.ino())
                    || self.read_commit()? != *expected
                {
                    return Err(invalid());
                }
                Ok(())
            };
            let ready = || {
                if cancelled() {
                    return Err(invalid());
                }
                same_location()?;
                self.backup_target_empty()
            };
            ready()?;
            checkpoint(CreatedCheckpoint::BeforeStaging)?;
            let mut identity = None;
            self.workspace.write_record(
                &expected.snapshot.bytes,
                || checkpoint(CreatedCheckpoint::StagedAndFlushed),
                |staged, snapshot| {
                    if !authenticate(&snapshot.bytes) {
                        return Err(invalid());
                    }
                    checkpoint(CreatedCheckpoint::BeforePublish)?;
                    ready()?;
                    // Recheck the staged name after the potentially lengthy decrypt.
                    let actual = self
                        .workspace
                        .read_checked(staged, |name| self.open_private(name))?;
                    if actual != *snapshot {
                        return Err(invalid());
                    }
                    self.workspace.publish_new(staged, BACKUP)?;
                    identity = Some((actual.version.device, actual.version.inode));
                    checkpoint(CreatedCheckpoint::AfterPublish)
                },
            )?;
            same_location()?;
            let copy = self
                .workspace
                .read_checked(BACKUP, |name| self.open_private(name))?;
            if identity != Some((copy.version.device, copy.version.inode))
                || copy.bytes != expected.snapshot.bytes
            {
                return Err(invalid());
            }
            Ok(())
        })
    }
}

const RESTORED: &CStr = c"restored.kdbx";

impl CreatedStore {
    pub(crate) fn portable_backup(&self, head: &Committed) -> io::Result<Snapshot> {
        if !self.is_test_library() {
            return Err(invalid());
        }
        self.locked(|| {
            if self.read_commit()? != *head {
                return Err(invalid());
            }
            let backup = self
                .workspace
                .read_checked(BACKUP, |name| self.open_private(name))?;
            if backup.bytes != head.snapshot.bytes {
                return Err(invalid());
            }
            Ok(backup)
        })
    }

    pub(crate) fn restore_portable_backup(
        &self,
        head: &Committed,
        backup: &Snapshot,
        id: Uuid,
        stopped: impl Fn() -> bool,
        authenticate: impl FnOnce(&[u8]) -> bool,
        checkpoint: impl Fn(CreatedCheckpoint) -> io::Result<()>,
    ) -> io::Result<PathBuf> {
        let library = self
            .library
            .as_ref()
            .filter(|_| self.is_test_library())
            .ok_or_else(invalid)?;
        self.locked(|| {
            let source = || {
                let expected = self.workspace.dir.metadata()?;
                let current = library.open_workspace(self.id)?.dir.metadata()?;
                if stopped()
                    || !private(&expected, 0o700)
                    || (expected.dev(), expected.ino()) != (current.dev(), current.ino())
                    || self.read_commit()? != *head
                    || self
                        .workspace
                        .read_checked(BACKUP, |name| self.open_private(name))?
                        != *backup
                {
                    return Err(invalid());
                }
                Ok(())
            };
            source()?;
            if backup.bytes != head.snapshot.bytes || !authenticate(&backup.bytes) || stopped() {
                return Err(invalid());
            }
            checkpoint(CreatedCheckpoint::BeforeStaging)?;
            let target = library.restore_workspace(id, true)?;
            let same_target = || {
                let expected = target.dir.metadata()?;
                let current = library.restore_workspace(id, false)?.dir.metadata()?;
                if !private(&expected, 0o700)
                    || (expected.dev(), expected.ino()) != (current.dev(), current.ino())
                {
                    return Err(invalid());
                }
                Ok(())
            };
            let read = |name: &CStr| {
                target.read_checked(name, |name| {
                    let file = target.open_regular(name)?;
                    if !private(&file.metadata()?, 0o600) {
                        return Err(invalid());
                    }
                    Ok(file)
                })
            };
            let mut identity = None;
            target.write_record(
                &backup.bytes,
                || checkpoint(CreatedCheckpoint::StagedAndFlushed),
                |staged, snapshot| {
                    checkpoint(CreatedCheckpoint::BeforePublish)?;
                    source()?;
                    same_target()?;
                    if read(staged)? != *snapshot || stopped() {
                        return Err(invalid());
                    }
                    target.publish_new(staged, RESTORED)?;
                    identity = Some((snapshot.version.device, snapshot.version.inode));
                    checkpoint(CreatedCheckpoint::AfterPublish)
                },
            )?;
            library.sync()?;
            source()?;
            same_target()?;
            let published = read(RESTORED)?;
            if published.bytes != backup.bytes
                || identity != Some((published.version.device, published.version.inode))
            {
                return Err(invalid());
            }
            Ok(target.path().join("restored.kdbx"))
        })
    }
}
