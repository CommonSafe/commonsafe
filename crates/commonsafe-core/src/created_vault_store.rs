//! Private, process-restartable storage for the experimental created-vault editor.
//! Trust is the OS user boundary. A checksum is not protection from the file owner.

#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]

use super::*;
use sha2::{Digest, Sha256};
#[cfg(any(target_os = "macos", test))]
use std::os::unix::fs::DirBuilderExt;
use std::sync::Arc;
#[path = "created_vault_library.rs"]
pub(crate) mod library;
use library::CreatedLibrary;

#[cfg(all(target_os = "macos", feature = "synthetic-editor"))]
#[path = "created_vault_portable_backup_store.rs"]
mod portable_backup;

#[cfg(target_os = "macos")]
#[path = "created_vault_recovery_store.rs"]
mod recovery;

#[cfg(all(target_os = "macos", feature = "synthetic-editor"))]
#[path = "created_vault_import_file.rs"]
mod import_file;
#[cfg(all(target_os = "macos", feature = "synthetic-editor"))]
pub(crate) use import_file::ImportFile;

const ROOT: &str = "/private/tmp";
const PREFIX: &str = "commonsafe-created-prototype.";
const MANIFEST: &CStr = c"committed-vault";
const MAGIC: &[u8; 8] = b"CSVAULT1";
const LIBRARY_MAGIC: &[u8; 8] = b"CSVLIB01";

pub(crate) struct CreatedStore {
    workspace: Workspace,
    id: Uuid,
    library: Option<Arc<CreatedLibrary>>,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Committed {
    pub(crate) name: CString,
    pub(crate) snapshot: Snapshot,
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "created-vault workspace or commit did not verify",
    )
}

fn private(meta: &Metadata, mode: u32) -> bool {
    // SAFETY: geteuid reads process identity without pointer arguments or ownership transfer.
    meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o7777 == mode
}

fn location(id: Uuid) -> PathBuf {
    Path::new(ROOT).join(format!("{PREFIX}{id}"))
}

#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WorkspaceCleanup {
    NoFailureReported,
    Failed,
}

/// After a new directory is owned, an initialization error calls for one
/// cleanup attempt. Keep that result separate from the original error.
#[cfg(any(target_os = "macos", test))]
fn finish_initialization<T>(
    result: io::Result<T>,
    cleanup: impl FnOnce() -> io::Result<()>,
) -> (io::Result<T>, WorkspaceCleanup) {
    let outcome = if result.is_err() && cleanup().is_err() {
        WorkspaceCleanup::Failed
    } else {
        WorkspaceCleanup::NoFailureReported
    };
    (result, outcome)
}

impl CreatedStore {
    #[cfg(test)]
    pub(crate) fn new() -> io::Result<Self> {
        Self::new_with_cleanup().0
    }

    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn new_with_cleanup() -> (io::Result<Self>, WorkspaceCleanup) {
        let id = Uuid::new_v4();
        let path = location(id);
        if let Err(error) = std::fs::DirBuilder::new().mode(0o700).create(&path) {
            return (Err(error), WorkspaceCleanup::NoFailureReported);
        }
        let result = (|| {
            let store = Self::open_directory(id)?;
            store.workspace.create(LOCK)?.sync_all()?;
            store.workspace.dir.sync_all()?;
            File::open(ROOT)?.sync_all()?;
            Ok(store)
        })();
        finish_initialization(result, || std::fs::remove_dir_all(&path))
    }

    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn open(id: Uuid) -> io::Result<Self> {
        Self::open_directory(id)
    }

    fn open_directory(id: Uuid) -> io::Result<Self> {
        if id.get_version() != Some(uuid::Version::Random) {
            return Err(invalid());
        }
        let path = location(id);
        let dir = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(&path)?;
        if !private(&dir.metadata()?, 0o700) {
            return Err(invalid());
        }
        Ok(Self {
            workspace: Workspace { path, dir },
            id,
            library: None,
        })
    }

    pub(crate) fn in_library(library: Arc<CreatedLibrary>, id: Uuid) -> io::Result<Self> {
        let workspace = library.open_workspace(id)?;
        Ok(Self {
            workspace,
            id,
            library: Some(library),
        })
    }

    pub(crate) fn initialize_in_library(
        library: Arc<CreatedLibrary>,
        label: &str,
    ) -> io::Result<Self> {
        let id = library.create_workspace()?;
        let store = Self::in_library(library.clone(), id)?;
        store.workspace.create(LOCK)?.sync_all()?;
        store
            .workspace
            .write_sync_record(library::LABEL, label.as_bytes(), || Ok(()))?;
        library.sync()?;
        Ok(store)
    }

    pub(crate) fn label(&self) -> io::Result<String> {
        let bytes = self
            .workspace
            .read_checked(library::LABEL, |name| self.open_private(name))?
            .bytes;
        let label = String::from_utf8(bytes).map_err(|error| {
            crate::redacted_io_error::invalid_encoding_data(
                "created-vault workspace or commit did not verify",
                error.into(),
            )
        })?;
        if !library::valid_label(&label) {
            return Err(invalid());
        }
        Ok(label)
    }

    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn path(&self) -> &Path {
        self.workspace.path()
    }

    #[cfg(all(target_os = "macos", feature = "synthetic-editor"))]
    pub(crate) fn is_test_library(&self) -> bool {
        self.library
            .as_ref()
            .and_then(|library| library.test_id())
            .is_some()
    }

    pub(crate) fn id(&self) -> Uuid {
        self.id
    }

    fn open_private(&self, name: &CStr) -> io::Result<File> {
        let file = self.workspace.open_regular(name)?;
        if !private(&file.metadata()?, 0o600) {
            return Err(invalid());
        }
        Ok(file)
    }

    fn locked<T>(&self, action: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        let lock = self.open_private(LOCK)?;
        // SAFETY: lock owns a live verified lock-inode fd which remains open through the
        // operation; flock borrows it without taking ownership.
        check(unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) })?;
        let current = if let Some(library) = &self.library {
            Self::in_library(library.clone(), self.id)?
        } else {
            Self::open_directory(self.id)?
        };
        let held = self.workspace.dir.metadata()?;
        let actual = current.workspace.dir.metadata()?;
        let bound_lock = lock.metadata()?;
        let current_lock = current.open_private(LOCK)?.metadata()?;
        if !private(&held, 0o700)
            || (held.dev(), held.ino()) != (actual.dev(), actual.ino())
            || (bound_lock.dev(), bound_lock.ino()) != (current_lock.dev(), current_lock.ino())
        {
            return Err(invalid());
        }
        action()
    }

    pub(crate) fn load(&self) -> io::Result<Committed> {
        self.locked(|| self.read_commit())
    }

    #[cfg(all(target_os = "macos", feature = "synthetic-editor"))]
    pub(crate) fn with_committed_head<T>(
        &self,
        head: &Committed,
        action: impl FnOnce() -> io::Result<T>,
    ) -> io::Result<T> {
        self.locked(|| {
            if self.read_commit()? != *head {
                return Err(invalid());
            }
            action()
        })
    }

    fn read_commit(&self) -> io::Result<Committed> {
        let data = self
            .workspace
            .read_checked(MANIFEST, |name| self.open_private(name))?
            .bytes;
        self.read_encoded_commit(&data)
    }

    fn read_encoded_commit(&self, data: &[u8]) -> io::Result<Committed> {
        let (length, magic) = if self.library.is_some() {
            (160, LIBRARY_MAGIC)
        } else {
            (144, MAGIC)
        };
        if data.len() != length {
            return Err(invalid());
        }
        let snapshot_id = data
            .strip_prefix(magic.as_slice())
            .and_then(|rest| rest.strip_prefix(self.id.as_bytes().as_slice()))
            .and_then(<[u8]>::first_chunk::<16>)
            .ok_or_else(invalid)?;
        let id = Uuid::from_bytes(*snapshot_id);
        if id.get_version() != Some(uuid::Version::Random) {
            return Err(invalid());
        }
        let name = snapshot_name(id)?;
        let snapshot = self
            .workspace
            .read_checked(&name, |name| self.open_private(name))
            // A missing committed snapshot is corruption, never an empty workspace.
            .map_err(|error| {
                crate::redacted_io_error::invalid_data(
                    "created-vault workspace or commit did not verify",
                    error,
                )
            })?;
        if self.encode(id, &snapshot)? != data {
            return Err(invalid());
        }
        Ok(Committed { name, snapshot })
    }

    #[cfg(target_os = "macos")]
    fn encode_commit(&self, commit: &Committed) -> io::Result<Vec<u8>> {
        let filename = commit.name.to_str().map_err(|error| {
            crate::redacted_io_error::invalid_encoding_data(
                "created-vault workspace or commit did not verify",
                error.into(),
            )
        })?;
        let id = filename
            .strip_prefix("created-")
            .and_then(|name| name.strip_suffix(".kdbx"))
            .and_then(|id| Uuid::parse_str(id).ok())
            .ok_or_else(invalid)?;
        self.encode(id, &commit.snapshot)
    }

    fn encode(&self, snapshot: Uuid, file: &Snapshot) -> io::Result<Vec<u8>> {
        let directory = self.workspace.dir.metadata()?;
        let mut record = Vec::with_capacity(160);
        record.extend_from_slice(if self.library.is_some() {
            LIBRARY_MAGIC
        } else {
            MAGIC
        });
        record.extend_from_slice(self.id.as_bytes());
        record.extend_from_slice(snapshot.as_bytes());
        let version = &file.version;
        for value in [
            directory.dev(),
            directory.ino(),
            version.device,
            version.inode,
            version.size,
        ] {
            record.extend_from_slice(&value.to_le_bytes());
        }
        for value in [
            version.modified.0,
            version.modified.1,
            version.changed.0,
            version.changed.1,
        ] {
            record.extend_from_slice(&value.to_le_bytes());
        }
        record.extend_from_slice(&Sha256::digest(&file.bytes));
        if let Some(library) = &self.library {
            let (device, inode) = library.identity()?;
            record.extend_from_slice(&device.to_le_bytes());
            record.extend_from_slice(&inode.to_le_bytes());
        }
        Ok(record)
    }

    pub(crate) fn publish(
        &self,
        previous: Option<&Committed>,
        bytes: &[u8],
        checkpoint: impl Fn(CreatedCheckpoint),
    ) -> io::Result<Committed> {
        self.locked(|| {
            match (previous, self.read_commit()) {
                (Some(expected), Ok(actual)) if *expected == actual => {}
                (None, Err(error)) if error.kind() == io::ErrorKind::NotFound => {}
                _ => return Err(invalid()),
            }

            self.publish_locked(
                bytes,
                |point| {
                    checkpoint(point);
                    Ok(())
                },
                |_, _| Ok(()),
            )
        })
    }

    // Caller already holds the verified workspace lease and checked the base.
    fn publish_locked(
        &self,
        bytes: &[u8],
        checkpoint: impl Fn(CreatedCheckpoint) -> io::Result<()>,
        before_manifest: impl FnOnce(&CStr, &Snapshot) -> io::Result<()>,
    ) -> io::Result<Committed> {
        let id = Uuid::new_v4();
        let name = snapshot_name(id)?;
        let mut staged_identity = None;
        checkpoint(CreatedCheckpoint::BeforeStaging)?;
        self.workspace.write_record(
            bytes,
            || {
                checkpoint(CreatedCheckpoint::StagedAndFlushed)?;
                Ok(())
            },
            |staged, verified| {
                staged_identity = Some((verified.version.device, verified.version.inode));
                checkpoint(CreatedCheckpoint::BeforePublish)?;
                self.workspace.publish_new(staged, &name)?;
                checkpoint(CreatedCheckpoint::AfterPublish)?;
                Ok(())
            },
        )?;
        let snapshot = self
            .workspace
            .read_checked(&name, |name| self.open_private(name))?;
        if staged_identity != Some((snapshot.version.device, snapshot.version.inode))
            || snapshot.bytes != bytes
        {
            return Err(invalid());
        }
        let record = self.encode(id, &snapshot)?;
        self.workspace.write_record(
            &record,
            || Ok(()),
            |staged, _| {
                checkpoint(CreatedCheckpoint::BeforeManifestCommit)?;
                before_manifest(&name, &snapshot)?;
                self.workspace.replace(staged, MANIFEST)?;
                checkpoint(CreatedCheckpoint::AfterManifestCommit)?;
                Ok(())
            },
        )?;
        Ok(Committed { name, snapshot })
    }
}

fn snapshot_name(id: Uuid) -> io::Result<CString> {
    CString::new(format!("created-{id}.kdbx"))
        .ok()
        .ok_or_else(invalid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_initialization_keeps_primary_error_after_cleanup() -> io::Result<()> {
        for cleanup in [
            Ok(()),
            Err(io::Error::from(io::ErrorKind::PermissionDenied)),
        ] {
            let expected = if cleanup.is_err() {
                WorkspaceCleanup::Failed
            } else {
                WorkspaceCleanup::NoFailureReported
            };
            let original = io::Error::from_raw_os_error(libc::EIO);
            let (result, outcome) = finish_initialization(Err::<(), _>(original), || cleanup);
            assert_eq!(outcome, expected);
            let primary = result
                .err()
                .ok_or_else(|| io::Error::other("Expected primary error"))?;
            assert_eq!(primary.raw_os_error(), Some(libc::EIO));
        }
        Ok(())
    }

    #[test]
    fn successful_store_initialization_leaves_cleanup_unattempted() -> io::Result<()> {
        let mut attempted = false;
        let (result, outcome) = finish_initialization(Ok(17), || {
            attempted = true;
            Ok(())
        });
        assert_eq!(result?, 17);
        assert!(!attempted);
        assert_eq!(outcome, WorkspaceCleanup::NoFailureReported);
        Ok(())
    }
}
