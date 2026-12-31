//! Standalone macOS demonstration. All paths and vault bytes originate here.
#![deny(clippy::unwrap_used, clippy::map_err_ignore)]
#[cfg(target_os = "macos")]
use commonsafe_core::{Vault, FIXTURE};
#[cfg(target_os = "macos")]
use std::{ffi::OsStr, io, os::unix::ffi::OsStrExt};

#[cfg(target_os = "macos")]
const MASTER: &str = "commonsafe-test";

#[cfg(target_os = "macos")]
fn edited_fixture(password: &str) -> io::Result<Vec<u8>> {
    let mut vault = Vault::open(FIXTURE, MASTER)
        .map_err(|error| io::Error::other(format!("fixture open failed: {error:?}")))?;
    let id = vault
        .entries()
        .find(|(_, title)| title == "Interop")
        .ok_or_else(|| io::Error::other("fixture entry missing"))?
        .0;
    vault
        .change_password(id, password)
        .map_err(|error| io::Error::other(format!("fixture edit failed: {error:?}")))?;
    vault
        .serialize(MASTER)
        .map_err(|error| io::Error::other(format!("fixture serialization failed: {error:?}")))
}

#[cfg(target_os = "macos")]
fn main() -> io::Result<()> {
    use commonsafe_core::atomic_save::{Phase, Workspace, VAULT};

    if std::env::args_os().len() != 1 {
        return Err(io::Error::other("usage: atomic_save (no arguments)"));
    }
    let candidate = edited_fixture("synthetic-after")?;
    let workspace = Workspace::new_reported()
        .map_err(|failure| io::Error::new(failure.primary_kind(), failure))?;
    println!("workspace={}", workspace.path().display());
    let source = workspace.snapshot()?;
    match workspace.save(&source, &candidate, |_| Ok(())) {
        Ok(backup) => {
            println!(
                "vault={}",
                workspace
                    .path()
                    .join(OsStr::from_bytes(VAULT.to_bytes()))
                    .display()
            );
            println!(
                "backup={}",
                workspace
                    .path()
                    .join(OsStr::from_bytes(backup.to_bytes()))
                    .display()
            );
            Ok(())
        }
        Err(failure) => {
            if let Some(pending) = failure.pending {
                eprintln!(
                    "pending={}",
                    workspace
                        .path()
                        .join(OsStr::from_bytes(pending.to_bytes()))
                        .display()
                );
            }
            if let Some(backup) = failure.backup {
                eprintln!(
                    "backup={}",
                    workspace
                        .path()
                        .join(OsStr::from_bytes(backup.to_bytes()))
                        .display()
                );
            }
            let status = match failure.phase {
                Phase::BeforeReplace => "vault was not replaced",
                Phase::Conflict => "source changed or could not be verified",
                Phase::AfterReplace => "vault replaced; directory sync failed",
            };
            Err(io::Error::other(format!("{status}: {}", failure.cause)))
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn main() -> std::process::ExitCode {
    eprintln!("The synthetic atomic save example requires macOS.");
    std::process::ExitCode::FAILURE
}
