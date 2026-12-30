use super::{invalid, Binding, Coordinator, Pending, Snapshot, MAX_CIPHERTEXT, MAX_PEERS};
#[cfg(all(target_os = "macos", feature = "synthetic-editor"))]
use crate::atomic_save::Workspace;
use sha2::{Digest, Sha256};
use std::{
    ffi::CStr,
    io::{self, Cursor, Read},
};

#[cfg(all(test, target_os = "macos", feature = "synthetic-editor"))]
#[path = "sync_journal_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "sync_journal_portable_tests.rs"]
mod portable_tests;

const RECOVERY: &CStr = c"sync-recovery.kdbx";
const PENDING: &CStr = c"sync-pending.bin";
const LEGACY_PEERS: &CStr = c"sync-conflicts.bin";
const PENDING_VERSION: &[u8; 8] = b"CS-SYNC2";
const LEGACY_VERSION: &[u8; 8] = b"CS-SYNC1";
const LEGACY_PEER_VERSION: &[u8; 8] = b"CS-PEER1";

/// The platform adapter owns the private directory, its stable lock, read
/// bounds and durability. A replacement publishes one complete record. If
/// acknowledgement fails after publication, a reopen can see the new record.
pub(crate) trait RecordStore {
    fn exclusive<T>(&self, operation: impl FnOnce() -> io::Result<T>) -> io::Result<T>;
    fn read_record(&self, name: &CStr) -> io::Result<Vec<u8>>;
    fn replace_record(&self, name: &CStr, bytes: &[u8]) -> io::Result<()>;
}

#[cfg(all(target_os = "macos", feature = "synthetic-editor"))]
impl RecordStore for Workspace {
    fn exclusive<T>(&self, operation: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        self.with_sync_lock(operation)
    }

    fn read_record(&self, name: &CStr) -> io::Result<Vec<u8>> {
        self.read(name).map(|snapshot| snapshot.bytes)
    }

    fn replace_record(&self, name: &CStr, bytes: &[u8]) -> io::Result<()> {
        self.write_sync_record(name, bytes, || Ok(()))
    }
}

pub(crate) struct Journal<'a, S> {
    store: &'a S,
}

impl<'a, S: RecordStore> Journal<'a, S> {
    pub(crate) fn new(store: &'a S) -> Self {
        Self { store }
    }

    pub(crate) fn stage(&self, pending: &Pending) -> io::Result<()> {
        self.store.exclusive(|| {
            match self.load_state() {
                Ok(existing) if existing.pending == *pending => return Ok(()),
                Ok(_) => return Err(invalid("a pending operation already exists")),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            match self.store.read_record(LEGACY_PEERS) {
                Ok(_) => return Err(invalid("conflicts exist without a pending operation")),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            match self.store.read_record(RECOVERY) {
                Ok(bytes) if bytes != pending.base.bytes => {
                    return Err(invalid("existing recovery bytes differ"));
                }
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    self.write(RECOVERY, &pending.base.bytes)?
                }
                Err(error) => return Err(error),
            }
            self.write_state(pending, &[])
        })
    }

    pub(crate) fn load(&self, binding: Binding) -> io::Result<Coordinator> {
        self.store.exclusive(|| {
            let state = self.load_state()?;
            if state.pending.binding != binding {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "sync binding differs",
                ));
            }
            Ok(state)
        })
    }

    pub(crate) fn keep_conflicts(&self, pending: &Pending, peers: &[Snapshot]) -> io::Result<()> {
        self.store.exclusive(|| {
            let previous = self.load_state()?;
            if previous.pending != *pending {
                return Err(invalid("pending operation differs during conflict write"));
            }
            if !previous
                .peers
                .iter()
                .all(|snapshot| peers.contains(snapshot))
            {
                return Err(invalid("conflict write would discard a retained snapshot"));
            }
            Coordinator::new(pending.clone(), peers.to_vec())?;
            if previous.peers == peers {
                return Ok(());
            }
            self.write_state(pending, peers)
        })
    }

    fn write(&self, name: &CStr, bytes: &[u8]) -> io::Result<()> {
        self.store.replace_record(name, bytes)
    }

    fn write_state(&self, pending: &Pending, peers: &[Snapshot]) -> io::Result<()> {
        let mut record = Vec::new();
        record.extend_from_slice(PENDING_VERSION);
        write_pending(&mut record, pending)?;
        record.push(u8::try_from(peers.len()).map_err(io::Error::other)?);
        for peer in peers {
            write_child(&mut record, peer)?;
        }
        // The candidate and all retained conflicts commit together. A restore
        // of this record and its independent recovery copy needs no sidecar.
        self.write(PENDING, &seal(record))
    }

    fn load_state(&self) -> io::Result<Coordinator> {
        let bytes = self.store.read_record(PENDING)?;
        let mut record = Cursor::new(unseal(&bytes)?);
        let version = read_array::<8>(&mut record)?;
        if version != *PENDING_VERSION && version != *LEGACY_VERSION {
            return Err(invalid("unsupported pending sync record"));
        }
        let binding = Binding {
            account: read_array(&mut record)?,
            vault: read_array(&mut record)?,
        };
        let operation = read_array(&mut record)?;
        let base_revision = read_array(&mut record)?;
        let digest = read_array::<32>(&mut record)?;
        let recovery = self.store.read_record(RECOVERY).map_err(|error| {
            crate::redacted_io_error::invalid_data(
                "pending operation has no readable recovery copy",
                error,
            )
        })?;
        let base = Snapshot::new(base_revision, None, recovery)?;
        if base.digest != digest {
            return Err(invalid("recovery checksum mismatch"));
        }
        let candidate = read_child(&mut record, base_revision)?;
        let pending = Pending::new(binding, operation, base, candidate)?;
        if version == *LEGACY_VERSION {
            require_end(&mut record)?;
            let peers = self.read_legacy_peers(&pending)?;
            return Coordinator::new(pending, peers);
        }
        let peers = read_peers(&mut record, base_revision)?;
        require_end(&mut record)?;
        Coordinator::new(pending, peers)
    }

    fn read_legacy_peers(&self, pending: &Pending) -> io::Result<Vec<Snapshot>> {
        // V1 recorded no indication that an optional sidecar ever existed.
        // Absence cannot establish that the operation has no conflicts.
        let saved = self.store.read_record(LEGACY_PEERS).map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                invalid(
                    "legacy conflict history missing; preserve and recover the original workspace",
                )
            } else {
                error
            }
        })?;
        let mut record = Cursor::new(unseal(&saved)?);
        if read_array::<8>(&mut record)? != *LEGACY_PEER_VERSION
            || read_array::<16>(&mut record)? != pending.operation
        {
            return Err(invalid(
                "legacy conflict record belongs to a different operation",
            ));
        }
        let peers = read_peers(&mut record, pending.base.revision)?;
        require_end(&mut record)?;
        Ok(peers)
    }
}

fn write_pending(record: &mut Vec<u8>, pending: &Pending) -> io::Result<()> {
    record.extend_from_slice(&pending.binding.account);
    record.extend_from_slice(&pending.binding.vault);
    record.extend_from_slice(&pending.operation);
    record.extend_from_slice(&pending.base.revision);
    record.extend_from_slice(&pending.base.digest);
    write_child(record, &pending.candidate)
}

fn read_peers(record: &mut Cursor<&[u8]>, base: super::Id) -> io::Result<Vec<Snapshot>> {
    let [count] = read_array(record)?;
    if usize::from(count) > MAX_PEERS {
        return Err(invalid("too many saved conflicts"));
    }
    (0..count).map(|_| read_child(record, base)).collect()
}

fn write_child(record: &mut Vec<u8>, snapshot: &Snapshot) -> io::Result<()> {
    record.extend_from_slice(&snapshot.revision);
    record.extend_from_slice(&snapshot.digest);
    let len = u32::try_from(snapshot.bytes.len()).map_err(io::Error::other)?;
    record.extend_from_slice(&len.to_le_bytes());
    record.extend_from_slice(&snapshot.bytes);
    Ok(())
}

fn read_child(record: &mut Cursor<&[u8]>, parent: super::Id) -> io::Result<Snapshot> {
    let revision = read_array(record)?;
    let digest = read_array::<32>(record)?;
    let len = u32::from_le_bytes(read_array(record)?) as usize;
    if len == 0 || len > MAX_CIPHERTEXT {
        return Err(invalid("invalid snapshot length in sync record"));
    }
    let mut bytes = vec![0; len];
    record.read_exact(&mut bytes)?;
    let child = Snapshot::new(revision, Some(parent), bytes)?;
    if child.digest != digest {
        return Err(invalid("snapshot checksum mismatch"));
    }
    Ok(child)
}

fn read_array<const N: usize>(record: &mut Cursor<&[u8]>) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    record.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn require_end(record: &mut Cursor<&[u8]>) -> io::Result<()> {
    if record.position() != record.get_ref().len() as u64 {
        return Err(invalid("trailing bytes in sync record"));
    }
    Ok(())
}

// Detect interrupted or damaged records, including changes to their binding and
// operation metadata. This local checksum is not an authenticated provider manifest.
fn seal(mut record: Vec<u8>) -> Vec<u8> {
    let checksum = Sha256::digest(&record);
    record.extend_from_slice(&checksum);
    record
}

fn unseal(record: &[u8]) -> io::Result<&[u8]> {
    let (payload, checksum) = record
        .split_last_chunk::<32>()
        .ok_or_else(|| invalid("truncated sync record"))?;
    let actual: [u8; 32] = Sha256::digest(payload).into();
    if actual != *checksum {
        return Err(invalid("sync record checksum mismatch"));
    }
    Ok(payload)
}
