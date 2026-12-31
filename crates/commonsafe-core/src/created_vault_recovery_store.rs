//! A single, exclusive recovery slot in the existing private workspace.
//! The record contains an exact prior commit and encrypted KDBX only.

use super::*;

const RECOVERY: &CStr = c"recoverable-draft";
const MARKER: &[u8; 8] = b"CSDRAFT1";

impl CreatedStore {
    pub(crate) fn write_recovery(
        &self,
        base: &Committed,
        bytes: &[u8],
        cancelled: impl Fn() -> bool,
        checkpoint: impl FnOnce(),
    ) -> io::Result<()> {
        self.write_recovery_observed(base, bytes, cancelled, checkpoint, || {})
    }

    pub(crate) fn write_recovery_observed(
        &self,
        base: &Committed,
        bytes: &[u8],
        cancelled: impl Fn() -> bool,
        checkpoint: impl FnOnce(),
        published: impl FnOnce(),
    ) -> io::Result<()> {
        self.locked(|| {
            if cancelled() || self.read_commit()? != *base {
                return Err(invalid());
            }
            let encoded = self.encode_commit(base)?;
            let capacity = MARKER
                .len()
                .checked_add(encoded.len())
                .and_then(|length| length.checked_add(32))
                .and_then(|length| length.checked_add(bytes.len()))
                .ok_or_else(invalid)?;
            let mut record = Vec::with_capacity(capacity);
            record.extend_from_slice(MARKER);
            record.extend_from_slice(&encoded);
            record.extend_from_slice(&Sha256::digest(bytes));
            record.extend_from_slice(bytes);
            self.workspace.write_record(
                &record,
                || {
                    checkpoint();
                    Ok(())
                },
                |stage, _| {
                    if cancelled() {
                        return Err(invalid());
                    }
                    self.workspace.publish_new(stage, RECOVERY)?;
                    published();
                    Ok(())
                },
            )
        })
    }

    #[cfg(feature = "synthetic-editor")]
    pub(crate) fn recovery_slot_empty(&self, base: &Committed) -> bool {
        self.locked(|| {
            if self.read_commit()? != *base {
                return Err(invalid());
            }
            let mut metadata = std::mem::MaybeUninit::<libc::stat>::uninit();
            // SAFETY: The directory fd and NUL-terminated name are live, and metadata
            // provides aligned writable stat storage. Its contents are never read.
            let status = unsafe {
                libc::fstatat(
                    self.workspace.dir.as_raw_fd(),
                    RECOVERY.as_ptr(),
                    metadata.as_mut_ptr(),
                    libc::AT_SYMLINK_NOFOLLOW,
                )
            };
            Ok(status == -1 && io::Error::last_os_error().kind() == io::ErrorKind::NotFound)
        })
        .unwrap_or(false)
    }

    pub(crate) fn read_recovery(&self, expected_head: &Committed) -> io::Result<(Snapshot, usize)> {
        self.locked(|| self.read_recovery_record(expected_head, false))
    }

    #[cfg(feature = "synthetic-editor")]
    pub(crate) fn read_current_recovery(
        &self,
        expected_head: &Committed,
    ) -> io::Result<(Snapshot, usize)> {
        self.locked(|| self.read_recovery_record(expected_head, true))
    }

    fn read_recovery_record(
        &self,
        expected_head: &Committed,
        require_current_base: bool,
    ) -> io::Result<(Snapshot, usize)> {
        let head = self.read_commit()?;
        if head != *expected_head {
            return Err(invalid());
        }
        let record = self
            .workspace
            .read_checked(RECOVERY, |name| self.open_private(name))?;
        let encoded_head = self.encode_commit(&head)?;
        let remaining = record.bytes.strip_prefix(MARKER).ok_or_else(invalid)?;
        let (base, remaining) = remaining
            .split_at_checked(encoded_head.len())
            .ok_or_else(invalid)?;
        if require_current_base && base != encoded_head {
            return Err(invalid());
        }
        let (digest, bytes) = remaining.split_at_checked(32).ok_or_else(invalid)?;
        self.read_encoded_commit(base)?;
        if bytes.is_empty() || Sha256::digest(bytes).as_slice() != digest {
            return Err(invalid());
        }
        let offset = record
            .bytes
            .len()
            .checked_sub(bytes.len())
            .ok_or_else(invalid)?;
        Ok((record, offset))
    }

    #[cfg(feature = "synthetic-editor")]
    pub(crate) fn publish_recovery(
        &self,
        head: &Committed,
        expected: &Snapshot,
        offset: usize,
        cancelled: impl Fn() -> bool,
        authenticate: impl FnOnce(&[u8], &[u8]) -> bool,
        checkpoint: impl Fn(CreatedCheckpoint) -> io::Result<()>,
    ) -> io::Result<Committed> {
        if !self.is_test_library() || cancelled() {
            return Err(invalid());
        }
        self.locked(|| {
            let verify = || {
                let (record, start) = self.read_recovery_record(head, true)?;
                if record != *expected || start != offset || cancelled() {
                    return Err(invalid());
                }
                Ok(())
            };
            verify()?;
            let bytes = expected.bytes.get(offset..).ok_or_else(invalid)?;
            // Both authenticated inputs and the final manifest check are inside
            // this same verified directory lease.
            if !authenticate(&head.snapshot.bytes, bytes) || cancelled() {
                return Err(invalid());
            }
            self.publish_locked(bytes, checkpoint, |name, published| {
                let actual = self
                    .workspace
                    .read_checked(name, |name| self.open_private(name))?;
                if actual != *published {
                    return Err(invalid());
                }
                verify()
            })
        })
    }

    #[cfg(feature = "synthetic-editor")]
    pub(crate) fn recovery_matches_saved(&self, head: &Committed) -> io::Result<bool> {
        self.locked(|| {
            let (draft, offset) = self.read_recovery_record(head, false)?;
            let encoded = self.encode_commit(head)?;
            let rest = draft.bytes.get(MARKER.len()..).ok_or_else(invalid)?;
            let recorded_base = rest.get(..encoded.len()).ok_or_else(invalid)?;
            let candidate = draft.bytes.get(offset..).ok_or_else(invalid)?;
            Ok(recorded_base != encoded && head.snapshot.bytes.as_slice() == candidate)
        })
    }

    pub(crate) fn discard_recovery(&self, head: &Committed, expected: &Snapshot) -> io::Result<()> {
        self.locked(|| {
            if self.read_commit()? != *head
                || self
                    .workspace
                    .read_checked(RECOVERY, |name| self.open_private(name))?
                    != *expected
            {
                return Err(invalid());
            }
            // SAFETY: The validated workspace directory fd is live under its lease; RECOVERY is a
            // static NUL-terminated name. unlinkat retains neither.
            check(unsafe { libc::unlinkat(self.workspace.dir.as_raw_fd(), RECOVERY.as_ptr(), 0) })?;
            self.workspace.dir.sync_all()
        })
    }
}
