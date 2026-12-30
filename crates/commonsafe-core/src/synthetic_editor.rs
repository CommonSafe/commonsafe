//! File operations for the isolated Mac editor target. No caller supplies a path.
use crate::{
    atomic_save::{Checkpoint, Phase, Snapshot, SyntheticFixture, Workspace, MASTER, VAULT},
    commonsafe_can_edit, commonsafe_lock, commonsafe_open, commonsafe_save, BytesVisitor,
};
use std::{
    ffi::{c_void, CString},
    io,
};

#[path = "synthetic_editor_review.rs"]
mod review;

#[cfg(debug_assertions)]
#[path = "drive_exact_metadata.rs"]
mod drive_exact_metadata;
#[cfg(debug_assertions)]
#[path = "synthetic_read_lifecycle.rs"]
mod read_lifecycle;

enum Contents {
    Fixture(Snapshot),
    Saved { bytes: Vec<u8>, name: CString },
    Conflict,
}

pub struct SyntheticEditor {
    fixture: SyntheticFixture,
    workspace: Workspace,
    contents: Contents,
    session: u64,
    backup: Option<String>,
    pending: Option<String>,
    #[cfg(debug_assertions)]
    read_lifecycle: Option<crate::sync::read_lifecycle::Lifecycle>,
}

impl SyntheticEditor {
    fn new() -> io::Result<Self> {
        Self::from_fixture(SyntheticFixture::Interop)
    }

    fn from_fixture(fixture: SyntheticFixture) -> io::Result<Self> {
        let workspace = Workspace::from_fixture(fixture)?;
        let base = workspace.snapshot()?;
        if base.bytes != fixture.bytes() {
            return Err(io::Error::other(
                "disposable fixture changed during creation",
            ));
        }
        Ok(Self {
            fixture,
            workspace,
            contents: Contents::Fixture(base),
            session: 0,
            backup: None,
            pending: None,
            #[cfg(debug_assertions)]
            read_lifecycle: None,
        })
    }

    fn lock(&mut self) {
        #[cfg(debug_assertions)]
        if let Some(mut lifecycle) = self.read_lifecycle.take() {
            lifecycle.lock();
        }
        commonsafe_lock(std::mem::take(&mut self.session));
    }

    #[deny(clippy::undocumented_unsafe_blocks)]
    fn unlock(&mut self) -> u64 {
        let (name, expected, editable) = match &self.contents {
            Contents::Fixture(base) => (VAULT, &base.bytes, true),
            Contents::Saved { bytes, name } => (name.as_c_str(), bytes, false),
            Contents::Conflict => return 0,
        };
        let Ok(current) = self.workspace.read(name) else {
            return 0;
        };
        if current.bytes != *expected
            || matches!(&self.contents, Contents::Fixture(base) if *base != current)
        {
            return 0;
        }
        // The byte comparison above admits only the embedded fixture or our own
        // committed ciphertext, before either can reach the KDBX parser.
        // SAFETY: The exact verified ciphertext Vec and static MASTER bytes are readable for
        // their precise lengths through open; session output is an exclusive separate field.
        let status = unsafe {
            commonsafe_open(
                current.bytes.as_ptr(),
                current.bytes.len(),
                MASTER.as_ptr(),
                MASTER.len(),
                &mut self.session,
            )
        };
        if status != 0 || (commonsafe_can_edit(self.session) == 1) != editable {
            self.lock();
        }
        self.session
    }

    #[deny(clippy::undocumented_unsafe_blocks)]
    fn save(&mut self, checkpoint: impl FnMut(Checkpoint) -> io::Result<()>) -> i32 {
        let Contents::Fixture(base) = &self.contents else {
            return 1;
        };
        extern "C" fn receive(context: *mut c_void, bytes: *const u8, len: usize) {
            // SAFETY: The save visitor supplies the encrypted byte buffer with exactly len
            // initialized bytes for the synchronous callback; no borrow escapes.
            let bytes = unsafe { std::slice::from_raw_parts(bytes, len) };
            // SAFETY: save passes its live exclusive Vec stack context, the synchronous callback
            // copies into it.
            unsafe { *context.cast::<Vec<u8>>() = bytes.to_vec() };
        }
        let mut encrypted = Vec::new();
        if commonsafe_save(
            self.session,
            (&mut encrypted as *mut Vec<u8>).cast(),
            Some(receive),
        ) != 0
        {
            return 1;
        }
        self.backup = None;
        self.pending = None;
        match self
            .workspace
            .save_independent(base, &encrypted, checkpoint)
        {
            Ok((backup, name)) => {
                self.backup = backup.into_string().ok();
                self.contents = Contents::Saved {
                    bytes: encrypted,
                    name,
                };
                self.lock();
                0
            }
            Err(failure) => {
                self.backup = failure.backup.and_then(|name| name.into_string().ok());
                self.pending = failure
                    .pending
                    .as_ref()
                    .and_then(|name| name.to_str().ok())
                    .map(str::to_owned);
                match failure.phase {
                    Phase::BeforeReplace => 1,
                    Phase::Conflict => {
                        self.contents = Contents::Conflict;
                        self.lock();
                        2
                    }
                    Phase::AfterReplace => {
                        self.contents =
                            failure
                                .pending
                                .map_or(Contents::Conflict, |name| Contents::Saved {
                                    bytes: encrypted,
                                    name,
                                });
                        self.lock();
                        3
                    }
                }
            }
        }
    }
}

impl Drop for SyntheticEditor {
    fn drop(&mut self) {
        self.lock();
    }
}

#[no_mangle]
pub extern "C" fn commonsafe_synthetic_create() -> *mut SyntheticEditor {
    SyntheticEditor::new().map_or(std::ptr::null_mut(), |editor| {
        Box::into_raw(Box::new(editor))
    })
}

#[no_mangle]
pub extern "C" fn commonsafe_synthetic_create_duplicates() -> *mut SyntheticEditor {
    SyntheticEditor::from_fixture(SyntheticFixture::Duplicates)
        .map_or(std::ptr::null_mut(), |editor| {
            Box::into_raw(Box::new(editor))
        })
}

#[no_mangle]
#[deny(clippy::undocumented_unsafe_blocks)]
/// # Safety
/// Non-null editor is the sole owned live SyntheticEditor pointer from a synthetic create
/// function, with no active borrows or calls. Close once and never reuse the pointer.
pub unsafe extern "C" fn commonsafe_synthetic_close(editor: *mut SyntheticEditor) {
    if !editor.is_null() {
        // SAFETY: Caller transfers sole ownership of the non-null editor allocated by a create
        // function, with all borrows ended.
        drop(unsafe { Box::from_raw(editor) });
    }
}

#[no_mangle]
/// # Safety
/// Editor is a live, aligned and exclusive mutable borrow for this call.
pub unsafe extern "C" fn commonsafe_synthetic_lock(editor: &mut SyntheticEditor) {
    editor.lock();
}

#[no_mangle]
#[deny(clippy::undocumented_unsafe_blocks)]
/// # Safety
/// Editor is a live exclusive mutable borrow. Non-null key points to len initialized immutable
/// bytes that remain readable through the synchronous call and do not alias mutable editor
/// state.
pub unsafe extern "C" fn commonsafe_synthetic_unlock(
    editor: &mut SyntheticEditor,
    key: *const u8,
    len: usize,
) -> u64 {
    editor.lock();
    if key.is_null()
        || len != MASTER.len()
        // SAFETY: Short-circuit checks reject null and wrong length first; caller guarantees the
        // readable immutable key span.
        || unsafe { std::slice::from_raw_parts(key, len) } != MASTER.as_bytes()
    {
        return 0;
    }
    editor.unlock()
}

#[no_mangle]
/// # Safety
/// Editor is a live aligned exclusive mutable borrow for the full call; do not close
/// concurrently.
pub unsafe extern "C" fn commonsafe_synthetic_save(editor: &mut SyntheticEditor) -> i32 {
    editor.save(|_| Ok(()))
}

#[no_mangle]
/// # Safety
/// Editor is live and immutably borrowed through the call. Callback context remains valid, and
/// path bytes are borrowed only during the synchronous callback, which returns normally
/// without mutating or freeing the editor.
pub unsafe extern "C" fn commonsafe_synthetic_path(
    editor: &SyntheticEditor,
    artifact: u32,
    context: *mut c_void,
    visit: Option<BytesVisitor>,
) {
    let name = match artifact {
        0 => match &editor.contents {
            Contents::Saved { name, .. } => name.to_str().ok(),
            _ => VAULT.to_str().ok(),
        },
        1 => editor.backup.as_deref(),
        2 => editor.pending.as_deref(),
        _ => None,
    };
    if let (Some(name), Some(visit)) = (name, visit) {
        let path = editor.workspace.path().join(name);
        let bytes = path.as_os_str().as_encoded_bytes();
        visit(context, bytes.as_ptr(), bytes.len());
    }
}

mod sync_adapter {
    use super::*;
    use crate::sync::{
        journal::Journal, BeginError, Binding, Id, Lookup, Observation, Pending, Snapshot, State,
        Transport,
    };

    pub(super) fn binding(fixture: SyntheticFixture) -> Binding {
        Binding {
            account: [0xa1; 16],
            vault: match fixture {
                SyntheticFixture::Interop => [0xb1; 16],
                SyntheticFixture::Duplicates => [0xb2; 16],
            },
        }
    }
    const BASE: Id = [1; 16];

    #[derive(Debug)]
    struct OperationIdentifierUnavailable(getrandom::Error);

    impl std::fmt::Display for OperationIdentifierUnavailable {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("operation identifier unavailable")
        }
    }

    impl std::error::Error for OperationIdentifierUnavailable {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.0)
        }
    }

    fn identifier() -> io::Result<Id> {
        let mut bytes = [0; 16];
        // Keep the existing public description and error kind. The OS randomness error itself
        // contains an error code, not the generated identifier or other fixture data.
        getrandom::fill(&mut bytes)
            .map_err(|error| io::Error::other(OperationIdentifierUnavailable(error)))?;
        Ok(bytes)
    }

    #[cfg(test)]
    #[test]
    fn identifier_failure_retains_safe_source_and_public_description() -> io::Result<()> {
        let cause = getrandom::Error::UNSUPPORTED;
        let error = io::Error::other(OperationIdentifierUnavailable(cause));
        assert_eq!(error.kind(), io::ErrorKind::Other);
        assert_eq!(error.to_string(), "operation identifier unavailable");
        let detail = error
            .get_ref()
            .and_then(|source| source.downcast_ref::<OperationIdentifierUnavailable>())
            .ok_or_else(|| io::Error::other("Synthetic identifier failure source missing"))?;
        let source = std::error::Error::source(detail)
            .and_then(|source| source.downcast_ref::<getrandom::Error>())
            .ok_or_else(|| io::Error::other("Synthetic identifier failure cause missing"))?;
        assert_eq!(*source, cause);
        Ok(())
    }

    #[derive(Debug)]
    struct SyncSessionUnavailable(BeginError);

    impl std::fmt::Display for SyncSessionUnavailable {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("sync session unavailable")
        }
    }

    impl std::error::Error for SyncSessionUnavailable {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.0)
        }
    }

    #[cfg(test)]
    #[test]
    fn sync_begin_preserves_state_and_safe_diagnostic_cause() -> io::Result<()> {
        for (cause, state) in [
            (BeginError::Locked, State::Stale),
            (BeginError::BindingMismatch, State::BindingMismatch),
            (
                BeginError::Entropy(getrandom::Error::UNSUPPORTED),
                State::Stale,
            ),
        ] {
            assert_eq!(cause.state(), state);
            let failure = io::Error::other(SyncSessionUnavailable(cause));
            assert_eq!(failure.kind(), io::ErrorKind::Other);
            assert_eq!(failure.to_string(), "sync session unavailable");
            let detail = failure
                .get_ref()
                .and_then(|source| source.downcast_ref::<SyncSessionUnavailable>())
                .ok_or_else(|| io::Error::other("Synthetic sync begin detail missing"))?;
            let cause = std::error::Error::source(detail)
                .and_then(|source| source.downcast_ref::<BeginError>())
                .ok_or_else(|| io::Error::other("Synthetic sync begin cause missing"))?;
            assert_eq!(cause.state(), state);
            if let BeginError::Entropy(expected) = cause {
                let entropy = std::error::Error::source(cause)
                    .and_then(|source| source.downcast_ref::<getrandom::Error>())
                    .ok_or_else(|| io::Error::other("Synthetic entropy cause missing"))?;
                assert_eq!(entropy, expected);
            }
        }
        Ok(())
    }

    pub(super) fn saved_bytes(editor: &SyntheticEditor) -> io::Result<&[u8]> {
        let Contents::Saved { bytes, name } = &editor.contents else {
            return Err(io::Error::other(
                "save a verified synthetic candidate first",
            ));
        };
        let backup = editor
            .backup
            .as_ref()
            .ok_or_else(|| io::Error::other("verified recovery copy required"))?;
        let backup = CString::new(backup.as_bytes()).map_err(io::Error::other)?;
        let fixture = editor.fixture.bytes();
        if editor.workspace.read(&backup)?.bytes != fixture
            || editor.workspace.snapshot()?.bytes != fixture
            || editor.workspace.read(name)?.bytes != *bytes
        {
            return Err(io::Error::other("synthetic candidate or recovery changed"));
        }
        Ok(bytes)
    }

    pub(super) fn stage(editor: &SyntheticEditor) -> io::Result<()> {
        let bytes = saved_bytes(editor)?;
        let journal = Journal::new(&editor.workspace);
        match journal.load(binding(editor.fixture)) {
            Ok(operation) if operation.pending.candidate.bytes == *bytes => return Ok(()),
            Ok(_) => return Err(io::Error::other("a different edit is already staged")),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        let pending = Pending::new(
            binding(editor.fixture),
            identifier()?,
            Snapshot::new(BASE, None, editor.fixture.bytes().to_vec())?,
            Snapshot::new(identifier()?, Some(BASE), bytes.to_vec())?,
        )?;
        journal.stage(&pending)
    }

    struct FixturePeer(Pending);

    impl Transport for FixturePeer {
        fn observe(self, lookup: Lookup) -> Observation {
            if self.0.binding != lookup.binding {
                return Observation::Denied;
            }
            Observation::Complete {
                binding: self.0.binding,
                base: self.0.base.reference(),
                siblings: vec![self.0.candidate],
            }
        }
    }

    pub(super) fn observe(editor: &SyntheticEditor, peer: &SyntheticEditor) -> io::Result<State> {
        let journal = Journal::new(&editor.workspace);
        let expected = binding(editor.fixture);
        let mut local = journal.load(expected)?;
        let remote = Journal::new(&peer.workspace).load(expected)?;
        let (ticket, lookup) = local
            .begin_detailed(expected)
            .map_err(|error| io::Error::other(SyncSessionUnavailable(error)))?;
        let observation = FixturePeer(remote.pending).observe(lookup);
        let pending = local.pending.clone();
        let result = local.finish(ticket, observation, |peers| {
            journal.keep_conflicts(&pending, peers)
        });
        local.lock();
        result
    }

    #[no_mangle]
    pub extern "C" fn commonsafe_synthetic_sync_stage(editor: &SyntheticEditor) -> i32 {
        i32::from(stage(editor).is_ok())
    }

    #[no_mangle]
    pub extern "C" fn commonsafe_synthetic_sync_state(editor: &SyntheticEditor) -> i32 {
        let result = (|| {
            let workspace = Workspace::reopen_synthetic(editor.workspace.path())?;
            if workspace.snapshot()?.bytes != editor.fixture.bytes() {
                return Err(io::Error::other("synthetic fixture differs"));
            }
            Journal::new(&workspace).load(binding(editor.fixture))
        })();
        match result {
            Ok(local) if local.peers.is_empty() => 1,
            Ok(_) => 2,
            Err(_) => 0,
        }
    }

    #[no_mangle]
    pub extern "C" fn commonsafe_synthetic_sync_observe_peer(
        editor: &SyntheticEditor,
        peer: &SyntheticEditor,
    ) -> i32 {
        match observe(editor, peer) {
            Ok(State::Conflict) => 2,
            _ => 0,
        }
    }
}

#[cfg(test)]
#[deny(clippy::undocumented_unsafe_blocks)]
mod tests {
    use super::*;
    use crate::{
        commonsafe_edit_entry, commonsafe_generate_password, commonsafe_reveal, Vault, FIXTURE,
    };
    use std::{fs, path::PathBuf};

    struct Cleanup(PathBuf);

    impl Drop for Cleanup {
        fn drop(&mut self) {
            crate::report_fixture_cleanup(fs::remove_dir_all(&self.0), module_path!());
        }
    }

    fn workspace() -> io::Result<(SyntheticEditor, Cleanup, [u8; 16])> {
        let editor = SyntheticEditor::new()?;
        let cleanup = Cleanup(editor.workspace.path().to_owned());
        let id = Vault::open(FIXTURE, MASTER)
            .map_err(|error| {
                io::Error::other(format!("Open fictional workspace fixture: {error:?}"))
            })?
            .entries()
            .find(|(_, title)| title == "Interop")
            .ok_or_else(|| io::Error::other("Find fictional workspace fixture entry"))?
            .0;
        Ok((editor, cleanup, *id.uuid().as_bytes()))
    }

    fn unlock(editor: &mut SyntheticEditor, key: &[u8]) -> u64 {
        // SAFETY: The editor is an exclusive mutable borrow and key is a safe live byte slice
        // through this call.
        unsafe { commonsafe_synthetic_unlock(editor, key.as_ptr(), key.len()) }
    }

    extern "C" fn receive(context: *mut c_void, bytes: *const u8, len: usize) {
        // SAFETY: The synchronous synthetic visitor supplies len initialized borrowed bytes;
        // the copy is completed before returning.
        let value = unsafe { std::slice::from_raw_parts(bytes, len) }.to_vec();
        // SAFETY: Test callers provide a live exclusive Vec context.
        unsafe { *context.cast::<Vec<u8>>() = value };
    }

    fn password(handle: u64, id: &[u8; 16]) -> Option<Vec<u8>> {
        let mut value = Vec::new();
        // SAFETY: The fixture UUID and separate exclusive stack Vec context stay live through the
        // synchronous reveal; receiver copies the borrowed output.
        let status = unsafe {
            commonsafe_reveal(
                handle,
                id.as_ptr(),
                (&mut value as *mut Vec<u8>).cast(),
                Some(receive),
            )
        };
        (status == 0).then_some(value)
    }

    fn edit(handle: u64, id: &[u8; 16], value: &[u8]) -> i32 {
        // SAFETY: The ID is a live 16-byte array and value is a live immutable byte slice for
        // this synchronous edit.
        unsafe { commonsafe_edit_entry(handle, id.as_ptr(), 4, value.as_ptr(), value.len()) }
    }

    #[test]
    #[deny(clippy::unwrap_used, clippy::indexing_slicing)]
    fn causal_conflicts_retain_encrypted_siblings_and_refuse_unobserved_parents() -> io::Result<()>
    {
        use crate::sync::{journal::Journal, Observation, Snapshot, State};
        use sync_adapter::{binding, observe, saved_bytes, stage};

        fn branch(value: &[u8]) -> io::Result<(SyntheticEditor, Cleanup, [u8; 16])> {
            let (mut editor, cleanup, id) = workspace()?;
            let session = unlock(&mut editor, MASTER.as_bytes());
            assert_eq!(edit(session, &id, value), 0);
            // SAFETY: The fixture editor is a live exclusive stack borrow with no concurrent use.
            assert_eq!(unsafe { commonsafe_synthetic_save(&mut editor) }, 0);
            stage(&editor)?;
            Ok((editor, cleanup, id))
        }

        let (local, _local_cleanup, id) = branch(b"local causal edit")?;
        let (reverse, _reverse_cleanup, _) = branch(b"reverse causal edit")?;
        let (a, _a_cleanup, _) = branch(b"peer A causal edit")?;
        let (b, _b_cleanup, _) = branch(b"peer B causal edit")?;
        let binding = binding(local.fixture);
        let read = |editor: &SyntheticEditor| {
            let reopened = Workspace::reopen_synthetic(editor.workspace.path())?;
            Journal::new(&reopened).load(binding)
        };
        let peer_a = read(&a)?.pending.candidate;
        let peer_b = read(&b)?.pending.candidate;

        for (editor, order) in [(&local, [&a, &b, &a]), (&reverse, [&b, &a, &b])] {
            let original = read(editor)?.pending;
            for peer in order {
                assert_eq!(observe(editor, peer)?, State::Conflict);
            }
            let mut restored = read(editor)?;
            assert_eq!(restored.pending, original);
            assert_eq!(restored.peers.len(), 2);
            for (peer, expected) in [
                (&peer_a, b"peer A causal edit"),
                (&peer_b, b"peer B causal edit"),
            ] {
                assert!(restored.peers.contains(peer));
                let vault = Vault::open(&peer.bytes, MASTER).map_err(|error| {
                    io::Error::other(format!("Open retained fictional fixture: {error:?}"))
                })?;
                let entry = vault
                    .db
                    .entry(keepass::db::EntryId::from_uuid(uuid::Uuid::from_bytes(id)))
                    .ok_or_else(|| io::Error::other("Find retained fixture entry"))?;
                assert_eq!(
                    entry
                        .get_password()
                        .ok_or_else(|| io::Error::other("Read retained fixture value"))?
                        .as_bytes(),
                    expected
                );
                assert!(vault.write_key().is_none());
            }

            // Even a valid encrypted KDBX cannot qualify as a sibling if the
            // journal cannot establish its direct ancestry. The second case
            // names a retained sibling, which is not the common base.
            let (successor, _successor_cleanup, _) = branch(b"unqualified successor")?;
            let successor = read(&successor)?.pending.candidate;
            let before = restored.peers.clone();
            for parent in [None, Some(peer_a.revision)] {
                let claimed = Snapshot::new(successor.revision, parent, successor.bytes.clone())?;
                let (ticket, lookup) = restored.begin(binding).map_err(|state| {
                    io::Error::other(format!("Begin fixture observation: {state:?}"))
                })?;
                assert_eq!(
                    restored.finish(
                        ticket,
                        Observation::Complete {
                            binding,
                            base: lookup.base,
                            siblings: vec![claimed],
                        },
                        |_| panic!("unsupported ancestry must not persist")
                    )?,
                    State::UnknownLineage
                );
                let unchanged = read(editor)?;
                assert_eq!(unchanged.pending, original);
                assert_eq!(unchanged.peers, before);
            }
            assert_eq!(saved_bytes(editor)?, original.candidate.bytes);
            assert_eq!(editor.workspace.snapshot()?.bytes, FIXTURE);
        }
        assert_eq!(saved_bytes(&a)?, peer_a.bytes);
        assert_eq!(saved_bytes(&b)?, peer_b.bytes);
        Ok(())
    }

    #[test]
    #[deny(clippy::unwrap_used, clippy::indexing_slicing)]
    fn generated_password_survives_save_then_reopens_read_only() -> io::Result<()> {
        let (mut editor, _cleanup, id) = workspace()?;
        assert_eq!(unlock(&mut editor, b"wrong-password"), 0);
        let original = unlock(&mut editor, MASTER.as_bytes());
        assert_eq!(commonsafe_can_edit(original), 1);

        assert_eq!(edit(original, &id, b"discard this"), 0);
        // SAFETY: The fixture editor is exclusively borrowed and remains live during lock.
        unsafe { commonsafe_synthetic_lock(&mut editor) };
        assert!(password(original, &id).is_none());
        assert_eq!(editor.workspace.snapshot()?.bytes, FIXTURE);

        let editable = unlock(&mut editor, MASTER.as_bytes());
        assert_eq!(
            password(editable, &id)
                .ok_or_else(|| io::Error::other("Read initial synthetic fixture value"))?,
            b"synthetic-before"
        );
        let mut generated = Vec::new();
        assert_eq!(
            commonsafe_generate_password(
                editable,
                24,
                (&mut generated as *mut Vec<u8>).cast(),
                Some(receive)
            ),
            0
        );
        assert_eq!(generated.len(), 24);
        assert_eq!(edit(editable, &id, &generated), 0);
        // SAFETY: The fixture editor is a live exclusive stack borrow with no concurrent use.
        assert_eq!(unsafe { commonsafe_synthetic_save(&mut editor) }, 0);
        assert!(password(editable, &id).is_none());
        assert_eq!(editor.workspace.snapshot()?.bytes, FIXTURE);
        let backup = editor.workspace.path().join(
            editor
                .backup
                .as_ref()
                .ok_or_else(|| io::Error::other("Find fixture backup filename"))?,
        );
        assert_eq!(fs::read(backup)?, FIXTURE);
        let reopened = unlock(&mut editor, MASTER.as_bytes());
        assert_eq!(commonsafe_can_edit(reopened), 0);
        assert_eq!(
            password(reopened, &id)
                .ok_or_else(|| io::Error::other("Read reopened synthetic fixture value"))?,
            generated
        );
        assert_ne!(edit(reopened, &id, b"read only"), 0);
        // SAFETY: The editor is a live exclusive mutable fixture borrow; refusal concerns
        // synthetic source state.
        assert_ne!(unsafe { commonsafe_synthetic_save(&mut editor) }, 0);
        Ok(())
    }

    #[test]
    fn refuses_another_fixture_before_unlock() -> io::Result<()> {
        let (mut editor, _cleanup, _) = workspace()?;
        // The core can edit this other fixture, but this editor admits only Interop.
        fs::write(
            editor.workspace.path().join("vault.kdbx"),
            crate::DUPLICATES_FIXTURE,
        )?;
        assert_eq!(unlock(&mut editor, MASTER.as_bytes()), 0);
        // SAFETY: The editor is a live exclusive mutable fixture borrow; refusal concerns
        // synthetic source state.
        assert_ne!(unsafe { commonsafe_synthetic_save(&mut editor) }, 0);
        assert_eq!(
            editor.workspace.snapshot()?.bytes,
            crate::DUPLICATES_FIXTURE
        );
        Ok(())
    }

    #[test]
    #[deny(clippy::unwrap_used, clippy::indexing_slicing)]
    fn conflict_locks_and_keeps_the_other_writers_copy() -> io::Result<()> {
        let (mut editor, _cleanup, id) = workspace()?;
        let handle = unlock(&mut editor, MASTER.as_bytes());
        assert_eq!(edit(handle, &id, b"pending editor change"), 0);
        let live = editor.workspace.path().join("vault.kdbx");
        // An independently staged replacement with identical bytes is still a different source.
        let replacement = editor.workspace.path().join("other-writer.kdbx");
        fs::write(&replacement, FIXTURE)?;
        fs::rename(replacement, &live)?;
        let replacement_version = editor.workspace.snapshot()?;
        // SAFETY: The fixture editor is live and exclusively borrowed during conflict refusal.
        assert_eq!(unsafe { commonsafe_synthetic_save(&mut editor) }, 2);
        assert_eq!(editor.workspace.snapshot()?, replacement_version);
        assert!(editor.pending.is_some() && editor.backup.is_some());
        assert!(password(handle, &id).is_none());
        assert_eq!(unlock(&mut editor, MASTER.as_bytes()), 0);
        Ok(())
    }

    #[test]
    #[deny(clippy::unwrap_used, clippy::indexing_slicing)]
    fn a_late_external_update_survives_a_successful_candidate_save() -> io::Result<()> {
        let (mut editor, _cleanup, id) = workspace()?;
        let handle = unlock(&mut editor, MASTER.as_bytes());
        assert_eq!(edit(handle, &id, b"independent candidate"), 0);
        let source = editor.workspace.path().join("vault.kdbx");
        assert_eq!(
            editor.save(|point| {
                if point == Checkpoint::BeforeFinalSync {
                    fs::write(&source, crate::DUPLICATES_FIXTURE)?;
                }
                Ok(())
            }),
            0
        );
        assert_eq!(fs::read(source)?, crate::DUPLICATES_FIXTURE);
        let reopened = unlock(&mut editor, MASTER.as_bytes());
        assert_eq!(commonsafe_can_edit(reopened), 0);
        assert_eq!(
            password(reopened, &id)
                .ok_or_else(|| io::Error::other("Read reopened synthetic fixture value"))?,
            b"independent candidate"
        );
        Ok(())
    }

    #[test]
    #[deny(clippy::unwrap_used, clippy::indexing_slicing)]
    fn failure_status_preserves_retry_and_reports_uncertain_durability() -> io::Result<()> {
        let (mut editor, _cleanup, id) = workspace()?;
        let handle = unlock(&mut editor, MASTER.as_bytes());
        assert_eq!(edit(handle, &id, b"retry value"), 0);
        assert_eq!(
            editor.save(|point| if point == Checkpoint::DuringStageWrite {
                Err(io::Error::from_raw_os_error(libc::ENOSPC))
            } else {
                Ok(())
            }),
            1
        );
        assert_eq!(editor.workspace.snapshot()?.bytes, FIXTURE);
        assert_eq!(
            password(handle, &id)
                .ok_or_else(|| io::Error::other("Read retained synthetic fixture value"))?,
            b"retry value"
        );

        assert_eq!(
            editor.save(|point| if point == Checkpoint::BeforeFinalSync {
                Err(io::Error::from_raw_os_error(libc::EIO))
            } else {
                Ok(())
            }),
            3
        );
        assert!(editor.backup.is_some());
        assert!(password(handle, &id).is_none());
        let reopened = unlock(&mut editor, MASTER.as_bytes());
        assert_eq!(commonsafe_can_edit(reopened), 0);
        assert_eq!(
            password(reopened, &id)
                .ok_or_else(|| io::Error::other("Read reopened synthetic fixture value"))?,
            b"retry value"
        );

        let Contents::Saved { name, .. } = &editor.contents else {
            return Err(io::Error::other("Expected the independent fixture save"));
        };
        fs::write(
            editor
                .workspace
                .path()
                .join(name.to_str().map_err(io::Error::other)?),
            FIXTURE,
        )?;
        assert_eq!(unlock(&mut editor, MASTER.as_bytes()), 0);
        assert!(password(reopened, &id).is_none());
        Ok(())
    }
}
