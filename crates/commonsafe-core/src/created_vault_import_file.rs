//! Experimental import sources are private files materialized from embedded
//! fictional bytes. No caller path or file contents enter this boundary.

use super::*;
use zeroize::Zeroizing;

pub(crate) struct ImportFile {
    workspace: Workspace,
    name: CString,
    version: Version,
    expected: &'static [u8],
}

impl CreatedStore {
    pub(crate) fn new_import_file(&self, expected: &'static [u8]) -> io::Result<ImportFile> {
        if !self.is_test_library() || expected.is_empty() || expected.len() > 64 * 1024 {
            return Err(invalid());
        }
        self.locked(|| {
            let workspace = Workspace {
                path: self.workspace.path.clone(),
                dir: self.workspace.dir.try_clone()?,
            };
            let name =
                CString::new(format!("import-fixture-{}", Uuid::new_v4())).map_err(|error| {
                    crate::redacted_io_error::invalid_encoding_data(
                        "created-vault workspace or commit did not verify",
                        error.into(),
                    )
                })?;
            let mut version = None;
            self.workspace.write_record(
                expected,
                || Ok(()),
                |stage, inspected| {
                    self.workspace.publish_new(stage, &name)?;
                    let actual = Version::from(&self.open_private(&name)?.metadata()?);
                    if (actual.device, actual.inode)
                        != (inspected.version.device, inspected.version.inode)
                    {
                        return Err(invalid());
                    }
                    version = Some(actual);
                    Ok(())
                },
            )?;
            let source = ImportFile {
                workspace,
                name,
                version: version.ok_or_else(invalid)?,
                expected,
            };
            source.read()?;
            Ok(source)
        })
    }
}

impl ImportFile {
    fn checked(&self) -> io::Result<File> {
        let file = self.workspace.open_regular(&self.name)?;
        let meta = file.metadata()?;
        if !private(&meta, 0o600) || Version::from(&meta) != self.version {
            return Err(invalid());
        }
        Ok(file)
    }

    #[deny(clippy::arithmetic_side_effects)]
    pub(crate) fn read(&self) -> io::Result<Zeroizing<Vec<u8>>> {
        let mut file = self.checked()?;
        let limit = self.expected.len().checked_add(1).ok_or_else(invalid)?;
        let read_limit = u64::try_from(limit)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let mut bytes = Zeroizing::new(Vec::with_capacity(limit));
        (&mut file).take(read_limit).read_to_end(&mut bytes)?;
        if bytes.as_slice() != self.expected || Version::from(&file.metadata()?) != self.version {
            return Err(invalid());
        }
        self.checked()?;
        Ok(bytes)
    }
}

impl Drop for ImportFile {
    fn drop(&mut self) {
        if self.checked().is_ok() {
            // This is the review's unique, internally named fixture only.
            // SAFETY: The checked fixture file lives under a live directory descriptor and a
            // generated NUL-terminated name. unlinkat retains neither.
            unsafe { libc::unlinkat(self.workspace.dir.as_raw_fd(), self.name.as_ptr(), 0) };
        }
    }
}
