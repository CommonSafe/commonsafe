//! Review and seal separate candidates in the synthetic import test path.

use super::{browser, Column, Failure, Row, Table};
use crate::{
    created_model::{groups::validate_hierarchy, seal, MAX_CREATED_ENTRIES},
    created_vault::{Access, CreatedVault, Snapshot},
    group_is_live, valid_edit_value, with_session_result, with_session_state, EntryField, Vault,
};
use keepass::db::{fields, GroupId};
use std::{collections::BTreeMap, sync::atomic::Ordering};
use uuid::Uuid;

#[cfg(test)]
#[path = "spreadsheet_staging_tests.rs"]
mod tests;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum StagingError {
    Review,
    Preview(Failure),
    Destination,
    #[cfg(test)]
    WorkbookPreview(super::xlsx::WorkbookReviewCause),
    #[cfg(test)]
    WorkbookProjection(super::xlsx::WorkbookReviewCause),
}

pub(super) struct Authorized {
    vault: Uuid,
    session: u64,
    revision: u64,
    snapshot: Snapshot,
}

impl Authorized {
    pub(super) fn bind(editor: &CreatedVault) -> Result<Self, StagingError> {
        let Access::Editing(session) = editor.access else {
            return Err(StagingError::Destination);
        };
        let revision = with_session_result(session, |vault| {
            vault.write_key()?;
            vault.app_owned_revision
        })
        .ok_or(StagingError::Destination)?;
        Ok(Self {
            vault: editor.workspace.id(),
            session,
            revision,
            snapshot: editor.verified_latest().ok_or(StagingError::Destination)?,
        })
    }

    pub(super) fn matches_revision(&self, vault: &Vault) -> bool {
        vault.app_owned_revision == Some(self.revision)
    }

    pub(super) fn matches(&self, editor: &CreatedVault) -> bool {
        editor.workspace.id() == self.vault
            && matches!(editor.access, Access::Editing(session) if session == self.session)
            && with_session_result(self.session, |v| v.app_owned_revision) == Some(self.revision)
            && editor.verified_latest().as_ref() == Some(&self.snapshot)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Route {
    pub(super) vault: Uuid,
    pub(super) group: GroupId,
}

#[derive(Clone, Copy)]
pub(super) enum Decision {
    Skip,
    Add {
        route: Route,
        literal: bool,
        separate: bool,
    },
}

struct ReviewedRow<'a> {
    group: GroupId,
    group_label: &'a str,
    row: &'a Row,
}

pub(super) struct Review<'a> {
    columns: &'a [Column<'a>],
    by_vault: BTreeMap<Uuid, Vec<ReviewedRow<'a>>>,
    authorizations: &'a [Authorized],
}

pub(super) struct Stage {
    pub(super) vault: Uuid,
    pub(super) bytes: Vec<u8>,
}

#[deny(clippy::indexing_slicing)]
impl<'a> Review<'a> {
    #[deny(clippy::map_err_ignore)]
    pub(super) fn new(
        table: &'a Table,
        columns: &'a [Column<'a>],
        decisions: &[Decision],
        authorizations: &'a [Authorized],
    ) -> Result<Self, StagingError> {
        if decisions.len() != table.rows.len() {
            return Err(StagingError::Review);
        }
        let preview = table.preview(columns).map_err(StagingError::Preview)?;
        let index = |column| {
            columns
                .iter()
                .position(|candidate| *candidate == column)
                .ok_or(StagingError::Review)
        };
        let vault_column = index(Column::Vault)?;
        let group_column = index(Column::Group).or_else(|_| index(Column::BoundGroup))?;
        let password_column = index(Column::Password)?;
        let mut labels = BTreeMap::new();
        let mut group_labels = BTreeMap::new();
        let mut by_vault = BTreeMap::<_, Vec<_>>::new();
        for ((row, preview), decision) in table.rows.iter().zip(preview).zip(decisions) {
            let Decision::Add {
                route,
                literal,
                separate,
            } = *decision
            else {
                continue;
            };
            let cell = |position| {
                row.get(position)
                    .map(|value: &super::Text| value.as_str())
                    .ok_or(StagingError::Review)
            };
            if preview.incomplete_identity
                || cell(password_column)?.is_empty()
                || (preview.cells.iter().any(|cell| cell.formula_like) && !literal)
                || ((preview.duplicate_of.is_some() || preview.competing_values) && !separate)
            {
                return Err(StagingError::Review);
            }
            let vault_label = cell(vault_column)?;
            let group_label = cell(group_column)?;
            if !authorizations
                .iter()
                .any(|binding| binding.vault == route.vault)
                || labels
                    .insert(vault_label, route.vault)
                    .is_some_and(|prior| prior != route.vault)
                || group_labels
                    .insert((route.vault, group_label), route.group)
                    .is_some_and(|prior| prior != route.group)
            {
                return Err(StagingError::Destination);
            }
            by_vault.entry(route.vault).or_default().push(ReviewedRow {
                group: route.group,
                group_label,
                row,
            });
        }
        if by_vault.is_empty()
            || by_vault.len() != authorizations.len()
            || by_vault.len() != labels.len()
        {
            return Err(StagingError::Destination);
        }
        Ok(Self {
            columns,
            by_vault,
            authorizations,
        })
    }

    #[cfg(test)]
    fn stage(&self, editors: &[&CreatedVault]) -> Result<Vec<Stage>, StagingError> {
        self.stage_checked(editors, || false)
    }

    #[deny(clippy::arithmetic_side_effects)]
    pub(super) fn stage_checked(
        &self,
        editors: &[&CreatedVault],
        cancelled: impl Fn() -> bool + std::panic::RefUnwindSafe,
    ) -> Result<Vec<Stage>, StagingError> {
        if cancelled() {
            return Err(StagingError::Destination);
        }
        let bound: Vec<_> = self
            .authorizations
            .iter()
            .map(|authorization| {
                let editor = editors
                    .iter()
                    .copied()
                    .find(|editor| editor.workspace.id() == authorization.vault)?;
                authorization
                    .matches(editor)
                    .then_some((authorization, editor))
            })
            .collect::<Option<_>>()
            .ok_or(StagingError::Destination)?;
        let mut stages = Vec::new();
        for &(authorization, _) in &bound {
            let rows = self
                .by_vault
                .get(&authorization.vault)
                .ok_or(StagingError::Destination)?;
            let bytes = with_session_state(authorization.session, |live, closing| {
                let cancelled = || closing.load(Ordering::Acquire) || cancelled();
                let key = live.write_key()?.clone();
                let mut staged = Vault {
                    db: Vault::parse_bounded(
                        &authorization.snapshot.bytes,
                        key.clone(),
                        &cancelled,
                        true,
                    )
                    .ok()?,
                    save_key: Some(key),
                    app_owned_revision: None,
                };
                // Some of the prototype CRUD calls do not bump the revision.
                // The exact committed model must also equal the live model.
                if live.app_owned_revision != Some(authorization.revision) || live.db != staged.db {
                    return None;
                }
                let capacity = MAX_CREATED_ENTRIES.checked_sub(rows.len())?;
                if staged.db.iter_all_entries().nth(capacity).is_some() {
                    return None;
                }
                for row in rows {
                    if cancelled() {
                        return None;
                    }
                    add_row(&mut staged, row, self.columns)?;
                }
                validate_hierarchy(&staged.db)?;
                seal(&staged, cancelled)
            })
            .ok_or(StagingError::Destination)?;
            stages.push(Stage {
                vault: authorization.vault,
                bytes,
            });
        }
        if cancelled()
            || bound
                .iter()
                .any(|(authorization, editor)| !authorization.matches(editor))
        {
            return Err(StagingError::Destination);
        }
        Ok(stages)
    }
}

fn add_row(vault: &mut Vault, row: &ReviewedRow<'_>, columns: &[Column<'_>]) -> Option<()> {
    if !group_is_live(&vault.db, row.group) {
        return None;
    }
    let mut group = vault.db.group_mut(row.group)?;
    if group.name != row.group_label {
        return None;
    }
    let mut entry = group.add_entry();
    for (value, column) in row.row.iter().zip(columns) {
        let (key, protected, kind) = match column {
            Column::Title => (fields::TITLE, false, EntryField::Title),
            Column::Url => (fields::URL, false, EntryField::Url),
            Column::BrowserAddress { firefox, chrome } => {
                match browser::address(value, *firefox, *chrome)? {
                    browser::Address::Web => (fields::URL, false, EntryField::Url),
                    browser::Address::FirefoxMetadata => {
                        (browser::FIREFOX_ADDRESS, true, EntryField::Url)
                    }
                    browser::Address::AndroidMetadata => {
                        (browser::ANDROID_FACET, true, EntryField::Url)
                    }
                }
            }
            Column::OtpAuth if value.is_empty() => continue,
            Column::OtpAuth => {
                crate::totp::created_edit_needed(&entry, Some(value)).ok()?;
                (fields::OTP, true, EntryField::Notes)
            }
            Column::Username => (fields::USERNAME, false, EntryField::Username),
            Column::Password => (fields::PASSWORD, true, EntryField::Password),
            Column::Notes => (fields::NOTES, true, EntryField::Notes),
            Column::Custom { name, protected } => (*name, *protected, EntryField::Notes),
            Column::Ignore | Column::Vault | Column::Group | Column::BoundGroup => continue,
        };
        // Protected KDBX values round-trip as encoded bytes and retain CRLF.
        // Unprotected text must meet the existing editor's XML text policy.
        let valid = if protected {
            value.split('\r').all(|part| valid_edit_value(kind, part))
        } else {
            valid_edit_value(kind, value)
        };
        if !valid {
            return None;
        }
        if protected {
            entry.set_protected(key, value.as_str());
        } else {
            entry.set_unprotected(key, value.as_str());
        }
    }
    Some(())
}
