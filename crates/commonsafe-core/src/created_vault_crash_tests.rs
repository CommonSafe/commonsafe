#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]

use super::*;
use crate::Vault;
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::{
        fs::{symlink, PermissionsExt},
        process::ExitStatusExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const PASSWORD: &str = "Crash recovery test password only";
const PHASE: &str = "COMMONSAFE_CREATED_VAULT_CRASH_PHASE";
const HELPER: &str = "created_vault::crash_tests::interrupt_created_vault_helper";
const BOUNDARIES: [(&str, CreatedCheckpoint); 6] = [
    ("before-staging", CreatedCheckpoint::BeforeStaging),
    ("staged-and-flushed", CreatedCheckpoint::StagedAndFlushed),
    ("before-publish", CreatedCheckpoint::BeforePublish),
    ("after-publish", CreatedCheckpoint::AfterPublish),
    (
        "before-manifest-commit",
        CreatedCheckpoint::BeforeManifestCommit,
    ),
    (
        "after-manifest-commit",
        CreatedCheckpoint::AfterManifestCommit,
    ),
];

#[test]
#[ignore = "run only as a subprocess of created_snapshots_survive_interruption"]
fn interrupt_created_vault_helper() -> io::Result<()> {
    let Ok(name) = std::env::var(PHASE) else {
        return Ok(());
    };
    let step = BOUNDARIES
        .iter()
        .find(|(label, _)| *label == name)
        .ok_or_else(|| io::Error::other("Unknown synthetic interruption label"))?
        .1;
    let mut editor = CreatedVault::new(PASSWORD)?;
    assert_eq!(editor.add("Previously saved"), 0);
    editor.save()?;
    println!("WORKSPACE={}", editor.workspace.path().display());
    println!(
        "PRIOR={}",
        editor
            .latest
            .as_ref()
            .ok_or_else(|| io::Error::other("Missing synthetic prior snapshot"))?
            .name
            .to_str()
            .map_err(io::Error::other)?
    );
    io::stdout().flush()?;

    let mut proceed = [0];
    io::stdin().read_exact(&mut proceed)?;
    assert_eq!(proceed, *b"Y");
    assert_eq!(editor.add("New candidate"), 0);
    editor.save_checked(|checkpoint| {
        if checkpoint == step {
            // SAFETY: getpid takes no arguments and returns this synthetic subprocess's PID.
            let pid = unsafe { libc::getpid() };
            // SAFETY: The target is only this synthetic subprocess; the same existing test signal
            // is valid and no user pointer is passed.
            assert_eq!(unsafe { libc::kill(pid, libc::SIGKILL) }, 0);
            loop {
                thread::park();
            }
        }
    })?;
    Err(io::Error::other(
        "Synthetic interruption checkpoint not reached",
    ))
}

pub(super) struct ChildGuard(pub(super) Child);

impl ChildGuard {
    pub(super) fn wait_bounded(&mut self) -> io::Result<ExitStatus> {
        let deadline = Instant::now()
            .checked_add(Duration::from_secs(15))
            .ok_or_else(|| io::Error::other("Synthetic child wait deadline overflow"))?;
        loop {
            if let Some(status) = self.0.try_wait()? {
                return Ok(status);
            }
            assert!(Instant::now() < deadline, "interruption child did not exit");
            thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let killed = self.0.kill();
        // A successful wait confirms the fixture child has exited even if kill was unnecessary.
        if let Err(error) = self.0.wait() {
            crate::report_fixture_cleanup(killed, "Synthetic child termination");
            crate::report_fixture_cleanup(Err(error), "Synthetic child wait");
        }
    }
}

struct DisposableDir(PathBuf);

impl Drop for DisposableDir {
    fn drop(&mut self) {
        crate::report_fixture_cleanup(fs::remove_dir_all(&self.0), module_path!());
    }
}

fn inspect(bytes: &[u8], expected: &[&str]) -> io::Result<()> {
    let vault = Vault::open(bytes, PASSWORD)
        .map_err(|error| io::Error::other(format!("Read synthetic snapshot fixture: {error:?}")))?;
    assert!(vault.write_key().is_none());
    let mut titles: Vec<_> = vault.entries().map(|(_, title)| title).collect();
    titles.sort();
    assert_eq!(titles, expected);
    Ok(())
}

fn saved_context(child: &mut Child) -> io::Result<(PathBuf, String)> {
    let output = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("Missing fixture subprocess output"))?;
    let (ready, started) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut workspace = None;
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if let Some(path) = line.strip_prefix("WORKSPACE=") {
                workspace = Some(PathBuf::from(path));
            } else if let Some(name) = line.strip_prefix("PRIOR=") {
                if let Some(workspace) = workspace.take() {
                    if ready.send((workspace, name.to_owned())).is_err() {
                        eprintln!("Synthetic fixture context receiver closed before readback");
                    }
                }
            }
        }
    });
    started
        .recv_timeout(Duration::from_secs(15))
        .map_err(|error| {
            io::Error::other(format!("Previous fixture snapshot was not ready: {error}"))
        })
}

#[test]
fn created_snapshots_survive_interruption() -> io::Result<()> {
    for (label, step) in BOUNDARIES {
        let mut child = ChildGuard(
            Command::new(std::env::current_exe()?)
                .args(["--exact", HELPER, "--ignored", "--nocapture"])
                .env(PHASE, label)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()?,
        );
        let (path, prior_name) = saved_context(&mut child.0)?;
        assert_eq!(path.parent(), Some(Path::new("/private/tmp")));
        assert!(path
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            .ok_or_else(|| io::Error::other("Missing interruption workspace name"))?
            .starts_with("commonsafe-created-prototype."));
        let id = code_from_path(&path)?;
        let dir = DisposableDir(path);
        assert_eq!(
            Path::new(&prior_name).file_name(),
            Some(std::ffi::OsStr::new(&prior_name))
        );
        let prior_path = dir.0.join(prior_name);
        let prior = fs::read(&prior_path)?;
        inspect(&prior, &["Previously saved"])?;
        child
            .0
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("Missing interruption subprocess input"))?
            .write_all(b"Y")?;
        assert_eq!(
            child.wait_bounded()?.signal(),
            Some(libc::SIGKILL),
            "{label}"
        );

        assert_eq!(fs::read(&prior_path)?, prior, "{label}");
        let (mut published, mut staged) = (Vec::new(), Vec::new());
        for entry in fs::read_dir(&dir.0)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name
                .to_str()
                .ok_or_else(|| io::Error::other("Missing fixture artifact filename"))?;
            if name.starts_with("created-") && entry.path() != prior_path {
                published.push(entry.path());
            } else if name.starts_with("sync-stage-") {
                staged.push(entry.path());
            }
        }
        match step {
            CreatedCheckpoint::BeforeStaging => assert!(published.is_empty() && staged.is_empty()),
            CreatedCheckpoint::StagedAndFlushed | CreatedCheckpoint::BeforePublish => {
                assert!(published.is_empty());
                let [candidate] = staged.as_slice() else {
                    return Err(io::Error::other("Expected one staged fixture file"));
                };
                inspect(
                    &fs::read(candidate)?,
                    &["New candidate", "Previously saved"],
                )?;
            }
            CreatedCheckpoint::AfterPublish
            | CreatedCheckpoint::BeforeManifestCommit
            | CreatedCheckpoint::AfterManifestCommit => {
                if step == CreatedCheckpoint::BeforeManifestCommit {
                    assert_eq!(staged.len(), 1, "flushed manifest is not yet committed");
                } else {
                    assert!(staged.is_empty());
                }
                let [candidate] = published.as_slice() else {
                    return Err(io::Error::other("Expected one published fixture file"));
                };
                inspect(
                    &fs::read(candidate)?,
                    &["New candidate", "Previously saved"],
                )?;
            }
        }
        let restarted = CreatedVault::open_owned(id, PASSWORD)?;
        let selected = &restarted
            .latest
            .as_ref()
            .ok_or_else(|| io::Error::other("Missing restarted fixture generation"))?
            .snapshot
            .bytes;
        if step == CreatedCheckpoint::AfterManifestCommit {
            inspect(selected, &["New candidate", "Previously saved"])?;
        } else {
            assert_eq!(selected, &prior);
        }
        println!("PASS process interruption at {label}");
    }
    Ok(())
}

fn code_from_path(path: &Path) -> io::Result<Uuid> {
    let name = path
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .ok_or_else(|| io::Error::other("Missing fixture workspace directory name"))?;
    let id = name
        .strip_prefix("commonsafe-created-prototype.")
        .ok_or_else(|| io::Error::other("Unexpected fixture workspace prefix"))?;
    Uuid::parse_str(id).map_err(io::Error::other)
}

const RESTART_ROLE: &str = "COMMONSAFE_CREATED_RESTART_ROLE";
const WORKSPACE_CODE: &str = "COMMONSAFE_CREATED_RESTART_CODE";

#[test]
#[ignore = "run only as a subprocess of created_vault_reopens_in_a_new_process"]
fn restart_created_vault_helper() -> io::Result<()> {
    let Ok(role) = std::env::var(RESTART_ROLE) else {
        return Ok(());
    };
    let mut editor = match role.as_str() {
        "create" => CreatedVault::new(PASSWORD)?,
        "reopen" => CreatedVault::open_owned(
            Uuid::parse_str(&std::env::var(WORKSPACE_CODE).map_err(io::Error::other)?)
                .map_err(io::Error::other)?,
            PASSWORD,
        )?,
        "refuse" => {
            let id = Uuid::parse_str(&std::env::var(WORKSPACE_CODE).map_err(io::Error::other)?)
                .map_err(io::Error::other)?;
            assert!(CreatedVault::open_owned(id, "Wrong synthetic password").is_err());
            return Ok(());
        }
        _ => return Err(io::Error::other("Unexpected synthetic restart phase")),
    };
    assert_eq!(
        editor.add(if role == "create" {
            "First process"
        } else {
            "Second process"
        }),
        0
    );
    editor.save()?;
    println!("WORKSPACE={}", editor.workspace.path().display());
    println!(
        "PRIOR={}",
        editor
            .latest
            .as_ref()
            .ok_or_else(|| io::Error::other("Missing synthetic restart fixture snapshot"))?
            .name
            .to_str()
            .map_err(io::Error::other)?
    );
    io::stdout().flush()?;
    Ok(())
}

fn restart_child(role: &str, id: Option<Uuid>) -> io::Result<ChildGuard> {
    let mut child = Command::new(std::env::current_exe()?);
    child
        .args([
            "--exact",
            "created_vault::crash_tests::restart_created_vault_helper",
            "--ignored",
            "--nocapture",
        ])
        .env(RESTART_ROLE, role)
        .stdout(if role == "refuse" {
            Stdio::null()
        } else {
            Stdio::piped()
        });
    if let Some(id) = id {
        child.env(WORKSPACE_CODE, id.to_string());
    }
    Ok(ChildGuard(child.spawn()?))
}

#[test]
fn created_vault_reopens_in_a_new_process() -> io::Result<()> {
    let mut creator = restart_child("create", None)?;
    let (path, first_name) = saved_context(&mut creator.0)?;
    assert!(creator.wait_bounded()?.success());
    assert_eq!(path.parent(), Some(Path::new("/private/tmp")));
    let id = code_from_path(&path)?;
    let dir = DisposableDir(path);
    let first = dir.0.join(first_name);
    let first_bytes = fs::read(&first)?;
    inspect(&first_bytes, &["First process"])?;

    let mut denied = restart_child("refuse", Some(id))?;
    assert!(denied.wait_bounded()?.success());
    let mut editing = restart_child("reopen", Some(id))?;
    let (reopened_path, second_name) = saved_context(&mut editing.0)?;
    assert!(editing.wait_bounded()?.success());
    assert_eq!(reopened_path, dir.0);
    let second = dir.0.join(second_name);
    assert_ne!(first, second);
    assert_eq!(fs::read(&first)?, first_bytes);
    inspect(&fs::read(second)?, &["First process", "Second process"])?;
    Ok(())
}

#[test]
fn changed_manifest_directory_and_snapshot_are_refused() -> std::io::Result<()> {
    let mut editor = CreatedVault::new(PASSWORD)?;
    let id = editor.workspace.id();
    let dir = DisposableDir(editor.workspace.path().to_owned());
    assert!(
        CreatedVault::open_owned(id, PASSWORD).is_err(),
        "a directory is not provenance"
    );
    assert_eq!(editor.add("Saved"), 0);
    editor.save()?;
    let commit_file = dir.0.join("committed-vault");
    let manifest = fs::read(&commit_file)?;
    fs::set_permissions(&commit_file, fs::Permissions::from_mode(0o644))?;
    assert!(CreatedVault::open_owned(id, PASSWORD).is_err());
    fs::set_permissions(&commit_file, fs::Permissions::from_mode(0o600))?;
    fs::write(&commit_file, [&manifest[..], &[0u8]].concat())?;
    assert!(CreatedVault::open_owned(id, PASSWORD).is_err());
    fs::write(&commit_file, manifest)?;
    fs::set_permissions(&dir.0, fs::Permissions::from_mode(0o755))?;
    assert!(CreatedVault::open_owned(id, PASSWORD).is_err());
    fs::set_permissions(&dir.0, fs::Permissions::from_mode(0o700))?;
    assert!(CreatedVault::open_owned(id, PASSWORD).is_ok());

    let saved = editor
        .latest
        .as_ref()
        .ok_or_else(|| std::io::Error::other("Read synthetic fixture snapshot metadata"))?;
    let snapshot_path = dir.0.join(saved.name.to_str().map_err(|error| {
        std::io::Error::other(format!("Read synthetic fixture filename: {error}"))
    })?);
    let moved = dir.0.join("moved.kdbx");
    fs::rename(&snapshot_path, &moved)?;
    symlink(&moved, &snapshot_path)?;
    assert!(CreatedVault::open_owned(id, PASSWORD).is_err());
    fs::remove_file(&snapshot_path)?;
    fs::copy(&moved, &snapshot_path)?;
    // Bytes can still open read-only by the generic entry point, but the changed
    // version identity can no longer grant access through the committed workspace.
    assert!(CreatedVault::open_owned(id, PASSWORD).is_err());
    inspect(&fs::read(snapshot_path)?, &["Saved"])?;
    Ok(())
}

#[test]
fn a_second_editor_cannot_publish_over_a_newer_commit() -> io::Result<()> {
    let mut first = CreatedVault::new(PASSWORD)?;
    let _dir = DisposableDir(first.workspace.path().to_owned());
    first.save()?;
    let mut second = CreatedVault::open_owned(first.workspace.id(), PASSWORD)?;
    assert_eq!(first.add("From first"), 0);
    first.save()?;
    assert_eq!(second.add("Stale edit"), 0);
    assert!(second.save().is_err());
    let latest = first.workspace.load()?;
    inspect(&latest.snapshot.bytes, &["From first"])?;
    Ok(())
}
