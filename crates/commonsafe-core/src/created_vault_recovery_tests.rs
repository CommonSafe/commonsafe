use super::*;
use crate::{created_vault::crash_tests::ChildGuard, with_session_result};
use keepass::db::fields;
use std::{
    fs,
    os::{fd::AsRawFd, unix::process::ExitStatusExt},
    path::PathBuf,
    process::{Command, Stdio},
};

const PASSWORD: &str = "Synthetic recovery test only";
const CHILD: &str = "created_vault::recovery::tests::recovery_interruption_child";
const CHILD_ID: &str = "COMMONSAFE_SYNTHETIC_RECOVERY_INTERRUPTION";
const RECOVERY_FILE: &str = "recoverable-draft";

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        crate::report_fixture_cleanup(fs::remove_dir_all(&self.0), module_path!());
    }
}

fn workspace(entry: EntryId) -> std::io::Result<(CreatedVault, Scratch)> {
    let mut editor = CreatedVault::new(PASSWORD)?;
    let scratch = Scratch(editor.workspace.path().to_owned());
    with_session_result(editor.session(), |vault| {
        vault
            .db
            .root_mut()
            .add_entry_with_id(entry)
            .ok()?
            .set_unprotected(fields::TITLE, "Same synthetic title");
        Some(())
    })
    .ok_or_else(|| std::io::Error::other("Seed synthetic recovery fixture"))?;
    editor.save()?;
    Ok((editor, scratch))
}

fn has_title(handle: u64, title: &str) -> bool {
    with_session_result(handle, |vault| {
        Some(vault.entries().any(|(_, candidate)| candidate == title))
    }) == Some(true)
}

#[test]
#[ignore = "run only as a child of the synthetic recovery interruption test"]
fn recovery_interruption_child() -> std::io::Result<()> {
    let Ok(id) = std::env::var(CHILD_ID) else {
        return Ok(());
    };
    let editor = CreatedVault::open_owned(
        Uuid::parse_str(&id).map_err(std::io::Error::other)?,
        PASSWORD,
    )?;
    assert_eq!(editor.add("Interrupted candidate"), 0);
    editor.save_recovery(|| {
        // SAFETY: getpid takes no arguments and returns this fixture process ID.
        let pid = unsafe { libc::getpid() };
        // SAFETY: The target is this synthetic subprocess only; SIGKILL is a valid
        // signal and no user pointer is passed.
        assert_eq!(unsafe { libc::kill(pid, libc::SIGKILL) }, 0);
        loop {
            std::thread::park();
        }
    });
    Err(std::io::Error::other(
        "interruption checkpoint was not reached",
    ))
}

#[test]
fn recovery_refuses_interrupted_publication_and_reopens_verified_draft() -> std::io::Result<()> {
    let (mut editor, _scratch) = workspace(EntryId::from_uuid(Uuid::new_v4()))?;
    let base = editor.workspace.load()?;
    let id = editor.workspace.id();
    let mut child = ChildGuard(
        Command::new(std::env::current_exe()?)
            .args(["--ignored", "--exact", CHILD])
            .env(CHILD_ID, id.to_string())
            .stdout(Stdio::null())
            .spawn()?,
    );
    assert_eq!(child.wait_bounded()?.signal(), Some(libc::SIGKILL));
    assert!(editor.workspace.load()? == base);
    assert!(!editor.workspace.path().join(RECOVERY_FILE).exists());
    let mut fresh = CreatedVault::open_owned(id, PASSWORD)?;
    fresh.lock();
    assert!(fresh.open_recovery(PASSWORD).is_none());
    assert_eq!(editor.add("Verified candidate"), 0);
    assert!(editor.save_recovery(|| {}).is_some());
    editor.lock();
    assert!(editor.save_recovery(|| {}).is_none());
    assert!(fresh.open_recovery("Fictional wrong password").is_none());
    let recovered = fresh
        .open_recovery(PASSWORD)
        .ok_or_else(|| std::io::Error::other("Reopen synthetic recovery fixture"))?;
    assert_eq!(commonsafe_can_edit(recovered), 0);
    assert!(has_title(recovered, "Verified candidate"));
    assert!(!has_title(recovered, "Interrupted candidate"));
    assert!(fresh.save_recovery(|| {}).is_none());
    assert!(fresh.workspace.load()? == base);
    fresh.lock();
    assert!(!has_title(recovered, "Verified candidate"));
    Ok(())
}

#[test]
fn recovery_refuses_competing_lease_stale_writer_and_cross_vault_record() -> std::io::Result<()> {
    let entry = EntryId::from_uuid(Uuid::new_v4());
    let (mut first, _first) = workspace(entry)?;
    let (mut second, _second) = workspace(entry)?;
    let first_base = first.workspace.load()?;
    let second_base = second.workspace.load()?;
    let lock = fs::File::open(first.workspace.path().join("save.lock"))?;
    assert_eq!(
        // SAFETY: The separate live file owns a verified fixture lock descriptor during this
        // nonblocking probe; libc does not take ownership.
        unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
        0
    );
    assert!(first.save_recovery(|| {}).is_none());
    drop(lock);
    let mut stale = CreatedVault::open_owned(first.workspace.id(), PASSWORD)?;
    assert_eq!(first.add("Only in recovery"), 0);
    assert!(first.save_recovery(|| {}).is_some());
    let path = first.workspace.path().join(RECOVERY_FILE);
    let retained = fs::read(&path)?;
    assert_eq!(first.add("Do not replace recovery"), 0);
    assert!(first.save_recovery(|| {}).is_none());
    assert!(fs::read(&path)? == retained);
    assert!(first.workspace.load()? == first_base);
    fs::copy(&path, second.workspace.path().join(RECOVERY_FILE))?;
    second.lock();
    assert!(second.open_recovery(PASSWORD).is_none());
    assert!(second.workspace.load()? == second_base);
    first.save()?;
    assert!(stale.save_recovery(|| {}).is_none());
    stale.lock();
    assert!(stale.open_recovery(PASSWORD).is_none());
    first.lock();
    let draft = first
        .open_recovery(PASSWORD)
        .ok_or_else(|| std::io::Error::other("Open synthetic recovery fixture"))?;
    assert!(has_title(draft, "Only in recovery"));
    assert!(!has_title(draft, "Do not replace recovery"));
    assert!(fs::read(&path)? == retained);
    Ok(())
}

#[test]
fn recovery_discard_requires_the_exact_open_snapshot_and_rejects_corruption() -> std::io::Result<()>
{
    let (mut owner, _scratch) = workspace(EntryId::from_uuid(Uuid::new_v4()))?;
    let base = owner.workspace.load()?;
    assert_eq!(owner.add("First private draft"), 0);
    assert!(owner.save_recovery(|| {}).is_some());

    let workspace_id = owner.workspace.id();
    let open_view = || -> std::io::Result<_> {
        let mut editor = CreatedVault::open_owned(workspace_id, PASSWORD)?;
        editor.lock();
        let handle = editor
            .open_recovery(PASSWORD)
            .ok_or_else(|| std::io::Error::other("Open synthetic recovery fixture"))?;
        Ok((editor, handle))
    };
    let (mut first, handle) = open_view()?;
    let (mut stale, stale_handle) = open_view()?;
    assert!(owner.discard_recovery(owner.session()).is_none());
    assert!(first.discard_recovery(stale_handle).is_none());
    assert!(first.discard_recovery(handle).is_some());
    assert!(!has_title(handle, "First private draft"));
    assert_eq!(owner.add("Second private draft"), 0);
    assert!(owner.save_recovery(|| {}).is_some());
    assert!(stale.discard_recovery(stale_handle).is_none());

    let (mut fresh, handle) = open_view()?;
    assert!(has_title(handle, "Second private draft"));
    fresh.lock();

    let path = owner.workspace.path().join(RECOVERY_FILE);
    let mut bytes = fs::read(&path)?;
    *bytes
        .last_mut()
        .ok_or_else(|| std::io::Error::other("Missing synthetic fixture byte"))? ^= 1;
    fs::write(&path, bytes)?;
    assert!(fresh.open_recovery(PASSWORD).is_none());
    assert!(owner.save_recovery(|| {}).is_none());
    assert!(owner.workspace.load()? == base);
    Ok(())
}
