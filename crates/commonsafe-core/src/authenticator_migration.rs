//! Fixture-only review and separate encrypted staging of assembled TOTP batches.

use super::*;
use crate::{
    created_model::{groups::validate_hierarchy, MAX_CREATED_ENTRIES},
    group_is_live, with_session_state, Vault,
};
use keepass::db::{fields, GroupId};
use std::sync::atomic::Ordering;

#[path = "authenticator_migration_wire.rs"]
mod wire;
use wire::{Batch, Error, Record};

#[cfg(test)]
#[path = "authenticator_migration_tests.rs"]
mod tests;

#[path = "authenticator_migration_native.rs"]
mod native;

#[derive(Debug, PartialEq, Eq)]
struct Finding {
    position: usize,
    possible_existing_link: bool,
    repeated_label: bool,
    repeated_seed: bool,
}

impl Finding {
    fn requires_separate_review(&self) -> bool {
        self.possible_existing_link || self.repeated_label || self.repeated_seed
    }
}

#[derive(Clone, Copy)]
enum Decision {
    Skip,
    Import { reviewed_separate: bool },
}

struct Intake {
    workspace: Uuid,
    session: u64,
    group: GroupId,
    base: Committed,
    revision: u64,
    pending: Option<Batch>,
}

// Retain only closed categories at this boundary. In particular never keep raw workspace
// paths or parser details, and preserve the original cancellation precedence.
impl Error {
    fn destination_io(error: std::io::Error) -> Self {
        Self::DestinationIo(error.kind())
    }

    fn destination_vault(error: crate::Error, cancelled: bool) -> Self {
        if cancelled {
            Self::Cancelled
        } else {
            Self::DestinationVault(error.into())
        }
    }

    fn storage_io(error: std::io::Error, cancelled: bool) -> Self {
        if cancelled {
            Self::Cancelled
        } else {
            Self::StorageIo(error.kind())
        }
    }
}

impl Intake {
    fn bind(editor: &CreatedVault, session: u64, group: GroupId) -> Result<Self, Error> {
        if !editor.workspace.is_test_library()
            || !matches!(editor.access, Access::Editing(handle) if handle == session)
        {
            return Err(Error::Destination);
        }
        let base = editor.workspace.load().map_err(Error::destination_io)?;
        if editor.latest.as_ref() != Some(&base) {
            return Err(Error::Destination);
        }
        let revision = with_session_result(session, |vault| {
            vault.write_key()?;
            vault.db.group(group)?;
            if !group_is_live(&vault.db, group) {
                return None;
            }
            vault.app_owned_revision
        })
        .ok_or(Error::Destination)?;
        Ok(Self {
            workspace: editor.workspace.id(),
            session,
            group,
            base,
            revision,
            pending: Some(Batch::default()),
        })
    }

    fn current(&self, editor: &CreatedVault) -> bool {
        editor.workspace.is_test_library()
            && editor.workspace.id() == self.workspace
            && matches!(editor.access, Access::Editing(handle) if handle == self.session)
            && editor.latest.as_ref() == Some(&self.base)
            && with_session_result(self.session, |vault| vault.app_owned_revision)
                == Some(self.revision)
            && editor.workspace.load().ok().as_ref() == Some(&self.base)
    }

    fn cancel(&mut self) {
        self.pending = None;
    }

    fn receive(&mut self, editor: &CreatedVault, uri: &str) -> Result<(), Error> {
        let result = if !self.current(editor) {
            Err(Error::Destination)
        } else {
            self.pending.as_mut().ok_or(Error::Cancelled)?.receive(uri)
        };
        if result.is_err() {
            self.cancel();
        }
        result
    }

    fn preview(&mut self, editor: &CreatedVault) -> Result<Vec<Finding>, Error> {
        if !self.current(editor) {
            self.cancel();
            return Err(Error::Destination);
        }
        let records = self.pending.as_ref().ok_or(Error::Cancelled)?.complete()?;
        let result = with_session_result(self.session, |vault| findings(vault, &records));
        if result.is_none() {
            self.cancel();
        }
        result.ok_or(Error::Destination)
    }

    #[deny(clippy::arithmetic_side_effects)]
    fn stage(
        mut self,
        editor: &CreatedVault,
        decisions: &[Decision],
        confirmed: bool,
        is_cancelled: impl Fn() -> bool + std::panic::RefUnwindSafe,
        checkpoint: impl FnOnce() + std::panic::UnwindSafe,
    ) -> Result<usize, Error> {
        if !confirmed {
            return Err(Error::Review);
        }
        if is_cancelled() {
            return Err(Error::Cancelled);
        }
        let review = self.preview(editor)?;
        let records = self.pending.as_ref().ok_or(Error::Cancelled)?.complete()?;
        if decisions.len() != records.len() {
            return Err(Error::Review);
        }
        let mut approved = Vec::new();
        for ((finding, record), decision) in review.iter().zip(records).zip(decisions) {
            if let Decision::Import { reviewed_separate } = decision {
                if finding.requires_separate_review() && !reviewed_separate {
                    return Err(Error::Review);
                }
                approved.push(record);
            }
        }
        if approved.is_empty() {
            return Err(Error::Review);
        }
        with_session_state(self.session, |source, closing| {
            let cancelled = || closing.load(Ordering::Acquire) || is_cancelled();
            Some((|| {
                if source.app_owned_revision != Some(self.revision) {
                    return Err(Error::Destination);
                }
                let key = source.write_key().ok_or(Error::Destination)?.clone();
                let db =
                    Vault::parse_bounded(&self.base.snapshot.bytes, key.clone(), cancelled, true)
                        .map_err(|error| Error::destination_vault(error, cancelled()))?;
                if source.db != db || !group_is_live(&db, self.group) {
                    return Err(Error::Destination);
                }
                let max = MAX_CREATED_ENTRIES
                    .checked_sub(approved.len())
                    .ok_or(Error::Limit)?;
                if db.iter_all_entries().nth(max).is_some() {
                    return Err(Error::Limit);
                }
                let mut staged = Vault {
                    db,
                    save_key: Some(key),
                    app_owned_revision: None,
                };
                {
                    let mut group = staged.db.group_mut(self.group).ok_or(Error::Destination)?;
                    for record in &approved {
                        if cancelled() {
                            return Err(Error::Cancelled);
                        }
                        let otp = crate::totp::fixture_provisioning_uri(
                            &record.name,
                            &record.issuer,
                            &record.seed,
                            record.algorithm,
                            record.digits,
                        )
                        .map_err(Error::UnsupportedOtp)?;
                        let mut entry = group.add_entry();
                        entry.set_unprotected(fields::TITLE, record.name.as_str());
                        entry.set_protected(fields::OTP, otp.as_str());
                    }
                }
                validate_hierarchy(&staged.db).ok_or(Error::Destination)?;
                let bytes = seal(&staged, cancelled).ok_or_else(|| {
                    if cancelled() {
                        Error::Cancelled
                    } else {
                        Error::Storage
                    }
                })?;
                editor
                    .workspace
                    .write_recovery(&self.base, &bytes, cancelled, checkpoint)
                    .map_err(|error| Error::storage_io(error, cancelled()))?;
                Ok(approved.len())
            })())
        })
        .ok_or_else(|| {
            if is_cancelled() {
                Error::Cancelled
            } else {
                Error::Destination
            }
        })?
    }
}

fn findings(vault: &Vault, records: &[&Record]) -> Option<Vec<Finding>> {
    let entries: Vec<_> = vault
        .db
        .iter_all_entries()
        .filter(|entry| group_is_live(&vault.db, entry.parent_id()))
        .take(MAX_CREATED_ENTRIES + 1)
        .collect();
    if entries.len() > MAX_CREATED_ENTRIES {
        return None;
    }
    Some(
        records
            .iter()
            .enumerate()
            .map(|(position, record)| {
                let name = record.name.as_str();
                let account = if record.issuer.is_empty() {
                    name
                } else {
                    name.strip_prefix(record.issuer.as_str())
                        .and_then(|tail| tail.strip_prefix(':'))
                        .filter(|account| !account.is_empty())
                        .unwrap_or(name)
                };
                Finding {
                    position,
                    possible_existing_link: entries.iter().any(|entry| {
                        entry.get_title() == Some(name) || entry.get_username() == Some(account)
                    }),
                    repeated_label: records.iter().enumerate().any(|(index, other)| {
                        position != index
                            && record.name == other.name
                            && record.issuer == other.issuer
                    }),
                    repeated_seed: records
                        .iter()
                        .enumerate()
                        .any(|(index, other)| position != index && record.seed == other.seed),
                }
            })
            .collect(),
    )
}
