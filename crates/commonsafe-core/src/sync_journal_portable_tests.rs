#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]
#![deny(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::{
    commonsafe_can_edit, commonsafe_lock, commonsafe_open, commonsafe_save, EntryField, Vault,
    FIXTURE,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ffi::c_void,
    sync::Mutex,
};

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    BeforeReplace,
    AfterReplace,
}

struct FixtureStore {
    records: RefCell<HashMap<Vec<u8>, Vec<u8>>>,
    lease: Mutex<()>,
    fault: Cell<Fault>,
}

impl FixtureStore {
    fn empty() -> Self {
        Self {
            records: RefCell::new(HashMap::new()),
            lease: Mutex::new(()),
            fault: Cell::new(Fault::None),
        }
    }

    fn restored(&self) -> io::Result<Self> {
        let destination = Self::empty();
        for name in [RECOVERY, PENDING] {
            destination
                .records
                .borrow_mut()
                .insert(name.to_bytes().to_vec(), self.read_record(name)?);
        }
        Ok(destination)
    }
}

impl RecordStore for FixtureStore {
    fn exclusive<T>(&self, operation: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        let _lease = self
            .lease
            .try_lock()
            .map_err(|error| io::Error::new(io::ErrorKind::WouldBlock, error.to_string()))?;
        operation()
    }

    fn read_record(&self, name: &CStr) -> io::Result<Vec<u8>> {
        self.records
            .borrow()
            .get(name.to_bytes())
            .cloned()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
    }

    fn replace_record(&self, name: &CStr, bytes: &[u8]) -> io::Result<()> {
        let fault = self.fault.replace(Fault::None);
        if fault == Fault::BeforeReplace {
            return Err(io::Error::other("interrupted before fixture publish"));
        }
        self.records
            .borrow_mut()
            .insert(name.to_bytes().to_vec(), bytes.to_vec());
        if fault == Fault::AfterReplace {
            return Err(io::Error::other("fixture commit acknowledgement lost"));
        }
        Ok(())
    }
}

const BINDING: Binding = Binding {
    account: [2; 16],
    vault: [3; 16],
};
const KEY: &str = "commonsafe-test";

fn edited(id: u8, title: &str) -> io::Result<Snapshot> {
    let mut vault = Vault::open(FIXTURE, KEY)
        .map_err(|error| io::Error::other(format!("Open synthetic journal fixture: {error:?}")))?;
    let (entry, _) = vault
        .entries()
        .next()
        .ok_or_else(|| io::Error::other("Missing synthetic entry"))?;
    vault
        .edit_entry(entry, EntryField::Title, title)
        .map_err(|error| io::Error::other(format!("Edit synthetic journal fixture: {error:?}")))?;
    Snapshot::new(
        [id; 16],
        Some([1; 16]),
        vault.serialize(KEY).map_err(|error| {
            io::Error::other(format!("Serialize synthetic journal fixture: {error:?}"))
        })?,
    )
}

fn pending() -> io::Result<Pending> {
    Pending::new(
        BINDING,
        [4; 16],
        Snapshot::new([1; 16], None, FIXTURE.to_vec())?,
        edited(5, "synthetic staged edit")?,
    )
}

fn assert_read_only(snapshot: &Snapshot, title: &str) -> io::Result<()> {
    let reopened = Vault::open(&snapshot.bytes, KEY).map_err(|error| {
        io::Error::other(format!("Reopen synthetic journal fixture: {error:?}"))
    })?;
    assert_eq!(
        reopened
            .entries()
            .next()
            .ok_or_else(|| io::Error::other("Missing reopened synthetic entry"))?
            .1,
        title
    );

    extern "C" fn received(context: *mut c_void, _: *const u8, _: usize) {
        // SAFETY: The test passes its live exclusive stack bool to this synchronous visitor; no
        // pointer escapes.
        unsafe { *context.cast::<bool>() = true };
    }

    let mut handle = 0;
    assert_eq!(
        // SAFETY: Snapshot bytes and static test KEY are readable for their exact lengths and
        // handle is a separate exclusive stack output.
        unsafe {
            commonsafe_open(
                snapshot.bytes.as_ptr(),
                snapshot.bytes.len(),
                KEY.as_ptr(),
                KEY.len(),
                &mut handle,
            )
        },
        0
    );
    assert_ne!(handle, 0);
    let writable = commonsafe_can_edit(handle);
    let mut produced = false;
    let status = commonsafe_save(handle, (&mut produced as *mut bool).cast(), Some(received));
    commonsafe_lock(handle);
    assert_eq!(writable, 0);
    assert_ne!(status, 0);
    assert!(!produced);
    Ok(())
}

#[test]
fn two_file_restore_reopens_exact_synthetic_siblings_read_only() -> io::Result<()> {
    let disk = FixtureStore::empty();
    let local = pending()?;
    let peer = edited(6, "synthetic competing edit")?;
    let journal = Journal::new(&disk);
    journal.stage(&local)?;
    journal.keep_conflicts(&local, std::slice::from_ref(&peer))?;

    let restored = disk.restored()?;
    drop(disk);
    let recovered = Journal::new(&restored).load(BINDING)?;
    assert_eq!(recovered.pending, local);
    assert_eq!(recovered.pending.base.bytes, FIXTURE);
    assert_eq!(recovered.peers, [peer]);
    assert_read_only(&recovered.pending.candidate, "synthetic staged edit")?;
    assert_read_only(
        recovered
            .peers
            .first()
            .ok_or_else(|| io::Error::other("Missing synthetic competing peer"))?,
        "synthetic competing edit",
    )?;
    Ok(())
}

#[test]
fn lease_contention_and_interruption_before_replace_keep_previous_state() -> io::Result<()> {
    let disk = FixtureStore::empty();
    let local = pending()?;
    let first = edited(6, "synthetic first peer")?;
    let second = edited(7, "synthetic second peer")?;
    let journal = Journal::new(&disk);
    journal.stage(&local)?;
    journal.keep_conflicts(&local, std::slice::from_ref(&first))?;

    disk.exclusive(|| {
        let error = journal
            .keep_conflicts(&local, &[first.clone(), second.clone()])
            .err()
            .ok_or_else(|| io::Error::other("Synthetic contention unexpectedly succeeded"))?;
        assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
        Ok(())
    })?;
    disk.fault.set(Fault::BeforeReplace);
    assert!(journal
        .keep_conflicts(&local, &[first.clone(), second.clone()])
        .is_err());
    let restored = disk.restored()?;
    let result = Journal::new(&restored).load(BINDING)?;
    assert_eq!(result.pending, local);
    assert_eq!(result.peers, [first]);
    Ok(())
}

#[test]
fn interruption_after_replace_recovers_the_entire_new_record() -> io::Result<()> {
    let disk = FixtureStore::empty();
    let local = pending()?;
    let first = edited(6, "synthetic first peer")?;
    let second = edited(7, "synthetic second peer")?;
    let journal = Journal::new(&disk);
    journal.stage(&local)?;
    journal.keep_conflicts(&local, std::slice::from_ref(&first))?;

    let peers = [first, second];
    disk.fault.set(Fault::AfterReplace);
    assert!(journal.keep_conflicts(&local, &peers).is_err());
    let restored = disk.restored()?;
    let reopened = Journal::new(&restored);
    let result = reopened.load(BINDING)?;
    assert_eq!(result.pending, local);
    assert_eq!(result.peers, peers);
    reopened.keep_conflicts(&local, &peers)?;
    assert_eq!(reopened.load(BINDING)?.peers, peers);
    Ok(())
}
