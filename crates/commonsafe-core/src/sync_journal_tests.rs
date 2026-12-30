use super::*;
use crate::sync::{Id, Observation, State};
use std::{path::PathBuf, process::Command};

fn id(n: u8) -> Id {
    [n; 16]
}

fn binding() -> Binding {
    Binding {
        account: id(2),
        vault: id(3),
    }
}

fn pending() -> std::io::Result<Pending> {
    Pending::new(
        binding(),
        id(4),
        Snapshot::new(id(1), None, b"fixture base".to_vec())?,
        Snapshot::new(id(5), Some(id(1)), b"fixture candidate".to_vec())?,
    )
}

struct Scratch(Workspace, PathBuf);
impl Scratch {
    fn create() -> std::io::Result<Self> {
        let workspace = Workspace::new()?;
        let path = workspace.path().to_owned();
        Ok(Self(workspace, path))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        crate::report_fixture_cleanup(std::fs::remove_dir_all(&self.1), module_path!());
    }
}

#[test]
fn restart_loads_exact_operation_and_conflict_from_disk() -> std::io::Result<()> {
    let scratch = Scratch::create()?;
    let journal = Journal::new(&scratch.0);
    journal.stage(&pending()?)?;
    let status = Command::new(std::env::current_exe()?)
        .args([
            "--ignored",
            "--exact",
            "sync::journal::tests::restart_child",
        ])
        .env("COMMONSAFE_FIXTURE_SYNC_WORKSPACE", &scratch.1)
        .output()?;
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stdout)
    );
    assert!(String::from_utf8_lossy(&status.stdout).contains("1 passed"));
    let recovered = journal.load(binding())?;
    assert_eq!(recovered.pending, pending()?);
    let peer = recovered
        .peers
        .first()
        .ok_or_else(|| std::io::Error::other("Missing fictional fixture sibling"))?;
    assert_eq!(peer.bytes, b"fixture sibling");
    Ok(())
}

#[test]
#[ignore = "invoked by restart_loads_exact_operation_and_conflict_from_disk"]
fn restart_child() -> std::io::Result<()> {
    let path = PathBuf::from(
        std::env::var_os("COMMONSAFE_FIXTURE_SYNC_WORKSPACE")
            .ok_or_else(|| std::io::Error::other("Missing synthetic workspace fixture path"))?,
    );
    let workspace = Workspace::reopen_synthetic(&path)?;
    let journal = Journal::new(&workspace);
    let mut recovered = journal.load(binding())?;
    assert_eq!(recovered.pending, pending()?);
    use crate::sync::read_lifecycle::{
        Event, Failure, Lifecycle, Metadata, Poll, ReadOnlyTransport, ReadState, Selection,
    };
    struct Offline;
    impl ReadOnlyTransport for Offline {
        fn metadata(&mut self, _: Selection) -> Result<Metadata, Failure> {
            Err(Failure::Offline)
        }
        fn media(&mut self, _: Selection) -> Result<Vec<u8>, Failure> {
            panic!("offline restart must not request media")
        }
        fn cancelled(&self) -> bool {
            false
        }
    }
    let selection = Selection {
        binding: binding(),
        file: id(7),
    };
    let state = Lifecycle::new(selection).poll(
        &mut recovered,
        Poll {
            selection,
            exact_file_scope: true,
            event: Event::Open,
            now: 0,
            known_peer: None,
        },
        &mut Offline,
        |_| panic!("offline restart must not write the journal"),
    )?;
    assert_eq!(state, ReadState::Observed(State::Offline));
    assert_eq!(recovered.pending, pending()?);
    let (ticket, lookup) = recovered.begin(binding()).map_err(|state| {
        std::io::Error::other(format!("Begin synthetic fixture observation: {state:?}"))
    })?;
    let outcome = recovered.finish(
        ticket,
        Observation::Complete {
            binding: lookup.binding,
            base: lookup.base,
            siblings: vec![Snapshot::new(
                id(6),
                Some(id(1)),
                b"fixture sibling".to_vec(),
            )?],
        },
        |peers| journal.keep_conflicts(&pending()?, peers),
    )?;
    assert_eq!(outcome, State::Conflict);
    Ok(())
}

#[test]
fn partial_stage_recovers_on_retry_only_for_the_same_base() -> std::io::Result<()> {
    let scratch = Scratch::create()?;
    let journal = Journal::new(&scratch.0);
    std::fs::write(scratch.1.join("sync-recovery.kdbx"), &pending()?.base.bytes)?;
    assert_eq!(
        journal
            .load(binding())
            .err()
            .ok_or_else(|| io::Error::other("Expected incomplete fictional journal"))?
            .kind(),
        io::ErrorKind::NotFound
    );
    let mut wrong = pending()?;
    wrong.base = Snapshot::new(id(1), None, b"different recovery".to_vec())?;
    assert!(journal.stage(&wrong).is_err());
    journal.stage(&pending()?)?;
    assert_eq!(journal.load(binding())?.pending, pending()?);
    Ok(())
}

#[test]
fn journal_refuses_binding_mismatch_overwrite_and_corruption() -> std::io::Result<()> {
    let scratch = Scratch::create()?;
    let journal = Journal::new(&scratch.0);
    journal.stage(&pending()?)?;
    assert!(journal
        .load(Binding {
            account: id(6),
            ..binding()
        })
        .is_err());
    let mut different = pending()?;
    different.operation = id(7);
    assert!(journal.stage(&different).is_err());
    assert_eq!(journal.load(binding())?.pending, pending()?);
    std::fs::write(scratch.1.join("sync-recovery.kdbx"), b"corrupted")?;
    assert!(journal.load(binding()).is_err());
    Ok(())
}

#[test]
fn journal_refuses_conflict_update_that_would_erase_an_existing_branch() -> std::io::Result<()> {
    let scratch = Scratch::create()?;
    let journal = Journal::new(&scratch.0);
    journal.stage(&pending()?)?;
    let first = Snapshot::new(id(11), Some(id(1)), b"first".to_vec())?;
    let second = Snapshot::new(id(12), Some(id(1)), b"second".to_vec())?;
    journal.keep_conflicts(&pending()?, std::slice::from_ref(&first))?;
    assert!(journal
        .keep_conflicts(&pending()?, std::slice::from_ref(&second))
        .is_err());
    journal.keep_conflicts(&pending()?, &[first.clone(), second.clone()])?;
    assert_eq!(journal.load(binding())?.peers, [first, second]);
    Ok(())
}

#[test]
fn failed_commit_never_replaces_the_previous_journal_record() -> std::io::Result<()> {
    let scratch = Scratch::create()?;
    let journal = Journal::new(&scratch.0);
    journal.stage(&pending()?)?;
    assert!(scratch
        .0
        .write_sync_record(c"sync-pending.bin", b"wrong", || Err(io::Error::other(
            "injected disk failure"
        )))
        .is_err());
    assert_eq!(journal.load(binding())?.pending, pending()?);
    assert_eq!(
        std::fs::read(scratch.1.join("sync-recovery.kdbx"))?,
        b"fixture base"
    );
    Ok(())
}

#[test]
fn damaged_journal_metadata_cannot_silently_change_the_operation() -> std::io::Result<()> {
    let scratch = Scratch::create()?;
    let journal = Journal::new(&scratch.0);
    journal.stage(&pending()?)?;
    let path = scratch.1.join("sync-pending.bin");
    let mut raw = std::fs::read(&path)?;
    let fixture_byte = raw
        .get_mut(40)
        .ok_or_else(|| std::io::Error::other("Unexpected synthetic journal fixture length"))?;
    *fixture_byte ^= 1;
    std::fs::write(path, raw)?;
    assert!(journal.load(binding()).is_err());
    Ok(())
}

#[test]
fn restored_candidate_and_recovery_retain_all_confirmed_conflicts() -> std::io::Result<()> {
    let original = Scratch::create()?;
    let restored = Scratch::create()?;
    let journal = Journal::new(&original.0);
    journal.stage(&pending()?)?;
    let peers = [
        Snapshot::new(id(11), Some(id(1)), b"first sibling".to_vec())?,
        Snapshot::new(id(12), Some(id(1)), b"second sibling".to_vec())?,
    ];
    journal.keep_conflicts(&pending()?, &peers)?;

    // Replay a restore of the authoritative candidate/recovery pair without
    // relying on an independently copied conflict sidecar.
    for name in ["sync-pending.bin", "sync-recovery.kdbx"] {
        std::fs::copy(original.1.join(name), restored.1.join(name))?;
    }
    let result = Journal::new(&restored.0).load(binding())?;
    assert_eq!(result.pending, pending()?);
    assert_eq!(result.peers, peers);
    Ok(())
}

#[test]
#[deny(clippy::unwrap_used, clippy::indexing_slicing)]
fn legacy_restore_requires_conflict_record_and_upgrades_on_next_conflict_write() -> io::Result<()> {
    let scratch = Scratch::create()?;
    let journal = Journal::new(&scratch.0);
    let pending = pending()?;
    let first = Snapshot::new(id(11), Some(id(1)), b"first".to_vec())?;
    let second = Snapshot::new(id(12), Some(id(1)), b"second".to_vec())?;
    let mut legacy = LEGACY_VERSION.to_vec();
    write_pending(&mut legacy, &pending)?;
    journal.write(RECOVERY, &pending.base.bytes)?;
    journal.write(PENDING, &seal(legacy))?;
    assert_eq!(
        journal
            .load(binding())
            .err()
            .ok_or_else(|| io::Error::other("Missing expected legacy fixture error"))?
            .kind(),
        io::ErrorKind::InvalidData
    );
    assert!(journal.stage(&pending).is_err());
    let mut sidecar = LEGACY_PEER_VERSION.to_vec();
    sidecar.extend_from_slice(&pending.operation);
    sidecar.push(1);
    write_child(&mut sidecar, &first)?;
    journal.write(LEGACY_PEERS, &seal(sidecar))?;
    assert_eq!(
        journal.load(binding())?.peers.as_slice(),
        std::slice::from_ref(&first)
    );
    journal.keep_conflicts(&pending, &[first.clone(), second.clone()])?;
    std::fs::remove_file(scratch.1.join("sync-conflicts.bin"))?;
    assert_eq!(journal.load(binding())?.peers, [first, second]);
    Ok(())
}

#[test]
fn interrupted_conflict_publish_leaves_the_previous_candidate_and_sibling() -> std::io::Result<()> {
    let scratch = Scratch::create()?;
    let journal = Journal::new(&scratch.0);
    journal.stage(&pending()?)?;
    let first = Snapshot::new(id(11), Some(id(1)), b"first".to_vec())?;
    let second = Snapshot::new(id(12), Some(id(1)), b"second".to_vec())?;
    journal.keep_conflicts(&pending()?, std::slice::from_ref(&first))?;

    // A restored/second process cannot publish while a writer holds the lease.
    let reopened = Workspace::reopen_synthetic(&scratch.1)?;
    let another = Journal::new(&reopened);
    scratch.0.with_sync_lock(|| {
        assert!(another
            .keep_conflicts(&pending()?, &[first.clone(), second.clone()])
            .is_err());
        Ok(())
    })?;
    assert_eq!(
        another.load(binding())?.peers.as_slice(),
        std::slice::from_ref(&first)
    );
    assert_eq!(another.load(binding())?.pending, pending()?);
    another.keep_conflicts(&pending()?, &[first.clone(), second.clone()])?;
    assert_eq!(journal.load(binding())?.peers, [first, second]);
    Ok(())
}

#[test]
fn largest_allowed_conflict_set_restores_and_extra_peer_is_refused() -> std::io::Result<()> {
    let scratch = Scratch::create()?;
    let journal = Journal::new(&scratch.0);
    let pending = Pending::new(
        binding(),
        id(4),
        Snapshot::new(id(1), None, vec![1; MAX_CIPHERTEXT])?,
        Snapshot::new(id(5), Some(id(1)), vec![5; MAX_CIPHERTEXT])?,
    )?;
    journal.stage(&pending)?;
    let end = 11u8
        .checked_add(u8::try_from(MAX_PEERS).map_err(io::Error::other)?)
        .ok_or_else(|| io::Error::other("Fictional peer identifier range overflow"))?;
    let mut peers = (11..end)
        .map(|n| Snapshot::new(id(n), Some(id(1)), vec![n; MAX_CIPHERTEXT]))
        .collect::<std::io::Result<Vec<_>>>()?;
    journal.keep_conflicts(&pending, &peers)?;
    assert_eq!(journal.load(binding())?.peers, peers);

    peers.push(Snapshot::new(id(20), Some(id(1)), b"extra".to_vec())?);
    assert!(journal.keep_conflicts(&pending, &peers).is_err());
    peers.pop();
    let restored = journal.load(binding())?;
    assert_eq!(restored.pending, pending);
    assert_eq!(restored.peers, peers);
    Ok(())
}
