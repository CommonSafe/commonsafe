#[cfg(any(target_os = "macos", test))]
use crate::DUPLICATES_FIXTURE;
use crate::{Vault, FIXTURE};
use std::{
    ffi::{CStr, CString, OsStr},
    fs::{File, Metadata, OpenOptions},
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{
            ffi::OsStrExt,
            fs::{MetadataExt, OpenOptionsExt},
        },
    },
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[path = "created_vault_store.rs"]
pub(crate) mod created_store;

#[cfg(test)]
#[path = "atomic_save_tests.rs"]
#[deny(clippy::undocumented_unsafe_blocks)]
mod tests;

pub const VAULT: &CStr = c"vault.kdbx";
pub(crate) const MASTER: &str = "commonsafe-test";
const LOCK: &CStr = c"save.lock";
const MAX_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SyntheticFixture {
    Interop,
    #[cfg(any(target_os = "macos", test))]
    Duplicates,
}

impl SyntheticFixture {
    pub(crate) fn bytes(self) -> &'static [u8] {
        match self {
            Self::Interop => FIXTURE,
            #[cfg(any(target_os = "macos", test))]
            Self::Duplicates => DUPLICATES_FIXTURE,
        }
    }
}

pub struct Workspace {
    path: PathBuf,
    dir: File,
}

/// Sanitized failure report for the standalone synthetic workspace demonstration.
/// Legacy workspace constructors still return the original I/O error unchanged.
pub struct InitializationFailure {
    primary: io::Error,
    cleanup: CleanupOutcome,
}

enum CleanupOutcome {
    NotAttempted,
    Completed,
    Failed(io::ErrorKind),
}

impl InitializationFailure {
    fn before_workspace(primary: io::Error) -> Self {
        Self {
            primary,
            cleanup: CleanupOutcome::NotAttempted,
        }
    }

    fn with_cleanup(primary: io::Error, cleanup: io::Result<()>) -> Self {
        Self {
            primary,
            cleanup: match cleanup {
                Ok(()) => CleanupOutcome::Completed,
                Err(error) => CleanupOutcome::Failed(error.kind()),
            },
        }
    }

    pub fn primary_kind(&self) -> io::ErrorKind {
        self.primary.kind()
    }

    fn into_primary(self) -> io::Error {
        self.primary
    }
}

impl std::fmt::Display for InitializationFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "workspace initialization failed ({:?}); ",
            self.primary_kind()
        )?;
        match self.cleanup {
            CleanupOutcome::NotAttempted => f.write_str("cleanup not attempted"),
            CleanupOutcome::Completed => f.write_str("cleanup completed"),
            CleanupOutcome::Failed(kind) => write!(f, "cleanup failed ({kind:?})"),
        }
    }
}

impl std::fmt::Debug for InitializationFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self, f)
    }
}

impl std::error::Error for InitializationFailure {}

#[derive(Debug, Eq, PartialEq)]
pub struct Snapshot {
    version: Version,
    pub(crate) bytes: Vec<u8>,
}

#[derive(Debug, Eq, PartialEq)]
struct Version {
    device: u64,
    inode: u64,
    size: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl From<&Metadata> for Version {
    fn from(m: &Metadata) -> Self {
        Self {
            device: m.dev(),
            inode: m.ino(),
            size: m.len(),
            modified: (m.mtime(), m.mtime_nsec()),
            changed: (m.ctime(), m.ctime_nsec()),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    BeforeReplace,
    Conflict,
    AfterReplace,
}

#[derive(Debug)]
pub struct Failure {
    pub phase: Phase,
    pub cause: io::Error,
    pub pending: Option<CString>,
    pub backup: Option<CString>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Checkpoint {
    Locked,
    DuringStageWrite,
    DuringBackupWrite,
    BeforeReplace,
    Rename,
    BeforeFinalSync,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CreatedCheckpoint {
    BeforeStaging,
    StagedAndFlushed,
    BeforePublish,
    AfterPublish,
    BeforeManifestCommit,
    AfterManifestCommit,
}

impl Workspace {
    pub fn new() -> io::Result<Self> {
        Self::from_fixture(SyntheticFixture::Interop)
    }

    /// Create the same disposable fixture as `new`, with a redacted initialization/cleanup report.
    pub fn new_reported() -> Result<Self, InitializationFailure> {
        Self::from_fixture_reported(SyntheticFixture::Interop)
    }

    pub(crate) fn from_fixture(fixture: SyntheticFixture) -> io::Result<Self> {
        Self::from_fixture_reported(fixture).map_err(InitializationFailure::into_primary)
    }

    fn from_fixture_reported(fixture: SyntheticFixture) -> Result<Self, InitializationFailure> {
        Self::initialize(|workspace| workspace.create_checked(VAULT, fixture.bytes(), || Ok(())))
    }

    #[cfg(test)]
    pub(crate) fn empty() -> io::Result<Self> {
        Self::initialize(|_| Ok(())).map_err(InitializationFailure::into_primary)
    }

    #[deny(clippy::undocumented_unsafe_blocks)]
    fn initialize(
        prepare: impl FnOnce(&Self) -> io::Result<()>,
    ) -> Result<Self, InitializationFailure> {
        let mut template = b"/private/tmp/commonsafe-atomic-save.XXXXXX\0".to_vec();
        // mkdtemp creates the directory with mode 0700 and edits the writable template in place.
        // SAFETY: The owned mutable template has six trailing X characters followed by a NUL; libc
        // writes only within this live buffer.
        if unsafe { libc::mkdtemp(template.as_mut_ptr().cast()) }.is_null() {
            return Err(InitializationFailure::before_workspace(
                io::Error::last_os_error(),
            ));
        }
        let name = CStr::from_bytes_with_nul(&template)
            .map_err(io::Error::other)
            .map_err(InitializationFailure::before_workspace)?;
        let path = PathBuf::from(OsStr::from_bytes(name.to_bytes()));
        let workspace = (|| {
            let dir = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
                .open(&path)?;
            let workspace = Self {
                path: path.clone(),
                dir,
            };
            workspace.create(LOCK)?;
            prepare(&workspace)?;
            workspace.dir.sync_all()?;
            Ok(workspace)
        })();
        workspace.map_err(|primary| {
            InitializationFailure::with_cleanup(primary, std::fs::remove_dir_all(path))
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    #[deny(clippy::undocumented_unsafe_blocks)]
    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn reopen_synthetic(path: &Path) -> io::Result<Self> {
        let dir = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(path)?;
        let metadata = dir.metadata()?;
        // SAFETY: geteuid has no pointer arguments or caller-owned memory and simply reads
        // effective process identity.
        if metadata.uid() != unsafe { libc::geteuid() } || metadata.mode() & 0o077 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "private workspace required",
            ));
        }
        let workspace = Self {
            path: path.to_owned(),
            dir,
        };
        workspace.open_regular(LOCK)?;
        let original = workspace.snapshot()?;
        if original.bytes != FIXTURE && original.bytes != DUPLICATES_FIXTURE {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "synthetic workspace required",
            ));
        }
        Ok(workspace)
    }

    #[deny(clippy::undocumented_unsafe_blocks)]
    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn with_sync_lock<T>(&self, work: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        let lock = self.open_regular(LOCK)?;
        // SAFETY: lock is a live File descriptor for the validated stable lock inode; flock
        // borrows the descriptor without taking ownership.
        check(unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) })?;
        work()
    }

    // The caller holds the workspace lock. Publish only after validating the
    // complete temporary record, then flush the directory entry.
    pub(crate) fn write_sync_record(
        &self,
        name: &CStr,
        bytes: &[u8],
        before_publish: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        self.write_record(
            bytes,
            || Ok(()),
            |staged, _| {
                before_publish()?;
                self.replace(staged, name)
            },
        )
    }

    #[deny(clippy::undocumented_unsafe_blocks)]
    fn write_record(
        &self,
        bytes: &[u8],
        after_flush: impl FnOnce() -> io::Result<()>,
        publish: impl FnOnce(&CStr, &Snapshot) -> io::Result<()>,
    ) -> io::Result<()> {
        if bytes.len() as u64 > MAX_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "sync record exceeds size limit",
            ));
        }
        let temporary =
            CString::new(format!("sync-stage-{}", Uuid::new_v4())).map_err(io::Error::other)?;
        let mut file = self.create(&temporary)?;
        let result = (|| {
            file.write_all(bytes)?;
            file.sync_all()?;
            // SAFETY: file is a live descriptor; F_FULLFSYNC takes no pointer argument and the
            // extra integer argument is zero.
            check(unsafe { libc::fcntl(file.as_raw_fd(), libc::F_FULLFSYNC, 0) })?;
            drop(file);
            after_flush()?;
            let verified = self.read(&temporary)?;
            if verified.bytes != bytes {
                return Err(io::Error::other("sync record readback differs"));
            }
            publish(&temporary, &verified)?;
            self.dir.sync_all()
        })();
        if result.is_err() {
            // SAFETY: self.dir is a live directory descriptor and temporary is a live NUL-
            // terminated generated single file name; unlinkat does not retain either.
            unsafe { libc::unlinkat(self.dir.as_raw_fd(), temporary.as_ptr(), 0) };
        }
        result
    }

    pub fn snapshot(&self) -> io::Result<Snapshot> {
        self.read(VAULT)
    }

    pub fn save(
        &self,
        source: &Snapshot,
        candidate: &[u8],
        checkpoint: impl FnMut(Checkpoint) -> io::Result<()>,
    ) -> Result<CString, Failure> {
        self.stage_save(source, candidate, true, checkpoint)
            .map(|(backup, _)| backup)
    }

    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn save_independent(
        &self,
        source: &Snapshot,
        candidate: &[u8],
        checkpoint: impl FnMut(Checkpoint) -> io::Result<()>,
    ) -> Result<(CString, CString), Failure> {
        self.stage_save(source, candidate, false, checkpoint)
    }

    #[deny(clippy::undocumented_unsafe_blocks)]
    fn stage_save(
        &self,
        source: &Snapshot,
        candidate: &[u8],
        replace_source: bool,
        mut checkpoint: impl FnMut(Checkpoint) -> io::Result<()>,
    ) -> Result<(CString, CString), Failure> {
        let (lock, pending_name, backup_name) = (|| {
            let lock = self.open_regular(LOCK)?;
            // Each save opens a fresh description of the stable lock inode.
            // SAFETY: lock owns a live validated lock descriptor; flock borrows its fd, which is
            // kept open through the transaction.
            check(unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) })?;
            checkpoint(Checkpoint::Locked)?;

            let id = Uuid::new_v4();
            let pending_name =
                CString::new(format!("pending-{id}.kdbx")).map_err(io::Error::other)?;
            let backup_name =
                CString::new(format!("backup-{id}.kdbx")).map_err(io::Error::other)?;
            Ok((lock, pending_name, backup_name))
        })()
        .map_err(|cause| Failure {
            phase: Phase::BeforeReplace,
            cause,
            pending: None,
            backup: None,
        })?;

        let mut phase = Phase::BeforeReplace;
        let mut pending_retained = false;
        let mut backup_retained = false;
        let result = (|| {
            self.create_checked(&pending_name, candidate, || {
                checkpoint(Checkpoint::DuringStageWrite)
            })?;
            pending_retained = true;
            self.dir.sync_all()?;

            self.create_checked(&backup_name, &source.bytes, || {
                checkpoint(Checkpoint::DuringBackupWrite)
            })?;
            backup_retained = true;
            self.dir.sync_all()?;

            checkpoint(Checkpoint::BeforeReplace)?;
            phase = Phase::Conflict;
            if self.snapshot()? != *source {
                return Err(io::Error::other(
                    "source version or encrypted content differs",
                ));
            }
            phase = Phase::BeforeReplace;
            if replace_source {
                checkpoint(Checkpoint::Rename)?;
                self.replace(&pending_name, VAULT)?;
                pending_retained = false;
            }

            phase = Phase::AfterReplace;
            checkpoint(Checkpoint::BeforeFinalSync)?;
            self.dir.sync_all()
        })();
        drop(lock);
        match result {
            // The replacing caller discards the staged name after the rename.
            Ok(()) => Ok((backup_name, pending_name)),
            Err(cause) => Err(Failure {
                phase,
                cause,
                pending: pending_retained.then_some(pending_name),
                backup: backup_retained.then_some(backup_name),
            }),
        }
    }

    #[deny(clippy::undocumented_unsafe_blocks)]
    fn create_checked(
        &self,
        name: &CStr,
        bytes: &[u8],
        during_write: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        if bytes.len() as u64 > MAX_BYTES {
            return Err(io::Error::other("synthetic vault exceeds size limit"));
        }
        let mut file = self.create(name)?;
        let result = (|| {
            let (first, rest) = bytes.split_at(bytes.len() / 2);
            file.write_all(first)?;
            during_write()?;
            file.write_all(rest)?;
            file.sync_all()?;
            // On macOS this requests a flush through the device's write cache.
            // SAFETY: file is a live descriptor; F_FULLFSYNC takes no pointer argument and the
            // extra integer argument is zero.
            check(unsafe { libc::fcntl(file.as_raw_fd(), libc::F_FULLFSYNC, 0) })?;
            drop(file);

            let staged = self.read(name)?;
            if staged.bytes != bytes {
                return Err(io::Error::other("staged ciphertext differs"));
            }
            Vault::open(&staged.bytes, MASTER).map_err(|error| {
                crate::redacted_vault_error::invalid_data("staged KDBX could not reopen", error)
            })?;
            Ok(())
        })();
        if result.is_err() {
            // Best effort. An interrupted or failed write can leave an unverified artifact.
            // SAFETY: The live directory descriptor and borrowed NUL-terminated single name remain
            // valid during the call; no ownership is transferred.
            unsafe { libc::unlinkat(self.dir.as_raw_fd(), name.as_ptr(), 0) };
        }
        result
    }

    pub(crate) fn read(&self, name: &CStr) -> io::Result<Snapshot> {
        self.read_checked(name, |name| self.open_regular(name))
    }

    fn read_checked(
        &self,
        name: &CStr,
        open: impl Fn(&CStr) -> io::Result<File>,
    ) -> io::Result<Snapshot> {
        let mut file = open(name)?;
        let version = Version::from(&file.metadata()?);
        let mut bytes = Vec::new();
        (&mut file).take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(io::Error::other("synthetic vault exceeds size limit"));
        }
        if version != Version::from(&file.metadata()?) || version.size != bytes.len() as u64 {
            return Err(io::Error::other("file changed while reading"));
        }
        // Reopen the name to catch a replacement while reading the original descriptor.
        if version != Version::from(&open(name)?.metadata()?) {
            return Err(io::Error::other("file name changed while reading"));
        }
        Ok(Snapshot { version, bytes })
    }

    fn open_regular(&self, name: &CStr) -> io::Result<File> {
        let file = self.open(name, libc::O_RDONLY | libc::O_NONBLOCK)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.nlink() != 1 {
            return Err(io::Error::other("expected a single-link regular file"));
        }
        Ok(file)
    }

    fn create(&self, name: &CStr) -> io::Result<File> {
        self.open(name, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL)
    }

    #[deny(clippy::undocumented_unsafe_blocks)]
    fn open(&self, name: &CStr, flags: libc::c_int) -> io::Result<File> {
        let name_bytes = name.to_bytes();
        if name_bytes.is_empty() || name_bytes.contains(&b'/') || matches!(name_bytes, b"." | b"..")
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected a single file name",
            ));
        }
        // The descriptor and C string stay live for the call. Only this code owns the returned fd.
        // SAFETY: self.dir is live and name is a validated NUL-terminated single component; mode
        // uses promoted c_int variadic argument. The returned fd is owned only on success.
        let fd = unsafe {
            libc::openat(
                self.dir.as_raw_fd(),
                name.as_ptr(),
                flags | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                0o600 as libc::c_int,
            )
        };
        check(fd)?;
        // SAFETY: check rejected the failing fd; successful openat allocated a fresh owned
        // descriptor which is transferred once to File.
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    #[deny(clippy::undocumented_unsafe_blocks)]
    fn publish_new(&self, from: &CStr, to: &CStr) -> io::Result<()> {
        // Both names are internal. RENAME_EXCL refuses to replace existing content.
        let directory = self.dir.as_raw_fd();
        // SAFETY: The open directory descriptor and both borrowed NUL-terminated internal names
        // live through this synchronous rename; RENAME_EXCL requests no overwrite.
        check(unsafe {
            libc::renameatx_np(
                directory,
                from.as_ptr(),
                directory,
                to.as_ptr(),
                libc::RENAME_EXCL,
            )
        })
    }

    #[deny(clippy::undocumented_unsafe_blocks)]
    fn replace(&self, from: &CStr, to: &CStr) -> io::Result<()> {
        // Both names are generated internally and relative to the same open directory.
        let dir = self.dir.as_raw_fd();
        // SAFETY: self.dir stays live and both CStr names are valid NUL-terminated inputs through
        // the call; renameat retains no pointer or descriptor.
        check(unsafe { libc::renameat(dir, from.as_ptr(), dir, to.as_ptr()) })
    }
}

fn check(result: libc::c_int) -> io::Result<()> {
    if result == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
