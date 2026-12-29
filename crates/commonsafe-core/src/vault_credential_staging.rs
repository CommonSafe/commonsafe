//! Synthetic candidate sealing. No write or promotion of the committed source.

use super::{Access, CreatedVault, Snapshot};
use crate::{
    created_model::{open_authored, seal},
    with_session_result, with_session_state,
};
use keepass::DatabaseKey;
use std::{panic::RefUnwindSafe, sync::atomic::Ordering};
use uuid::Uuid;

#[path = "vault_credential_staging_tests.rs"]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Prepare,
    Seal,
    Return,
}

struct CredentialStage {
    workspace: Uuid,
    session: u64,
    revision: u64,
    original: Snapshot,
}

impl CredentialStage {
    fn bind(editor: &CreatedVault) -> Option<Self> {
        let Access::Editing(session) = editor.access else {
            return None;
        };
        let revision = with_session_result(session, |vault| {
            vault.write_key()?;
            vault.app_owned_revision
        })?;
        Some(Self {
            workspace: editor.workspace.id(),
            session,
            revision,
            original: editor.verified_latest()?,
        })
    }

    fn matches(&self, editor: &CreatedVault) -> bool {
        editor.workspace.id() == self.workspace
            && matches!(editor.access, Access::Editing(session) if session == self.session)
            && with_session_result(self.session, |vault| vault.app_owned_revision)
                == Some(self.revision)
            && editor.verified_latest().as_ref() == Some(&self.original)
    }

    fn seal_candidate(
        &self,
        editor: &CreatedVault,
        original: &str,
        replacement: &str,
        cancelled: impl Fn(Phase) -> bool + RefUnwindSafe,
    ) -> Option<Vec<u8>> {
        if !(1..=4096).contains(&original.len())
            || !(1..=4096).contains(&replacement.len())
            || original == replacement
            || cancelled(Phase::Prepare)
            || !self.matches(editor)
        {
            return None;
        }
        with_session_state(self.session, |live, closing| {
            let preparing = || closing.load(Ordering::Acquire) || cancelled(Phase::Prepare);
            let mut candidate = open_authored(&self.original.bytes, original, preparing)?;
            // The authenticated commit must still be the exact open model.
            // Existing draft operations may leave the revision unchanged.
            if live.app_owned_revision != Some(self.revision) || live.db != candidate.db {
                return None;
            }
            candidate.save_key = Some(DatabaseKey::new().with_password(replacement));
            let sealed = seal(&candidate, || {
                closing.load(Ordering::Acquire) || cancelled(Phase::Seal)
            })?;
            // Keep the edit session held through the final storage check.
            // A cooperating writer in another editor may have moved the head.
            (!cancelled(Phase::Return) && editor.verified_latest().as_ref() == Some(&self.original))
                .then_some(sealed)
        })
    }
}
