//! Debug-only in-process transport for the Mac synthetic editor.

#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]

use super::{drive_exact_metadata, sync_adapter, SyntheticEditor};
use crate::atomic_save::Workspace;
use crate::sync::{
    journal::Journal,
    read_lifecycle::{
        Event, Failure, Lifecycle, Metadata, Poll, ReadOnlyTransport, ReadState, Selection,
    },
    Snapshot, State, MAX_CIPHERTEXT,
};
use sha2::{Digest, Sha256};
use std::io;

// Fictional provider identity stays distinct from both internal IDs.
fn fixture_file(selection: Selection) -> &'static str {
    if selection.binding.vault == [0xb1; 16] {
        "fIxture-Aa_012-opaque_not-a-uuid"
    } else {
        "fixture-Bb_030-another-opaque-file"
    }
}

struct FixtureReply {
    metadata: Metadata,
    bytes: Vec<u8>,
    mode: u32,
    metadata_reads: u32,
    media_reads: u32,
}

impl ReadOnlyTransport for FixtureReply {
    fn metadata(&mut self, selection: Selection) -> Result<Metadata, Failure> {
        self.metadata_reads = self
            .metadata_reads
            .checked_add(1)
            .ok_or(Failure::Corrupted)?;
        if selection.binding.vault != self.metadata.selection.binding.vault {
            return Err(Failure::Denied);
        }
        let (status, body): (u16, &[u8]) = match self.mode {
            4 => return Err(Failure::Offline),
            5 => (
                403,
                br#"{"error":{"code":403,"errors":[{"reason":"insufficientFilePermissions"}]}}"#,
            ),
            6 => (
                403,
                br#"{"error":{"code":403,"errors":[{"reason":"userRateLimitExceeded"}]}}"#,
            ),
            7 => (401, b""),
            8 => (404, b""),
            10 => (503, b""),
            _ => (200, b""),
        };
        if status != 200 {
            return Err(drive_exact_metadata::status(status, body));
        }

        let id = if self.mode == 13 {
            "wrong-case-sensitive-id"
        } else {
            fixture_file(selection)
        };
        let mut version = self.metadata.version;
        if self.mode == 9 && self.metadata_reads == 2 {
            version = version.saturating_add(1);
        }
        let mut digest = self.metadata.digest;
        if self.mode == 21 && self.metadata_reads == 2 {
            digest[0] ^= 1;
        }
        let checksum: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        let json = match self.mode {
            16 => "\"version\":\"9223372036854775808\",".to_owned(),
            17 => format!("\"version\":\"{version}\",\"version\":\"{version}\","),
            18 => format!("\"version\":{version},"),
            _ => format!("\"version\":\"{version}\","),
        };
        let checksum_field = if self.mode == 19 {
            String::new()
        } else {
            format!("\"sha256Checksum\":\"{checksum}\",")
        };
        let json = format!(
            r#"{{"id":"{id}","mimeType":"application/octet-stream","trashed":false,"size":"{}",{json}{checksum_field}"isAppAuthorized":true,"capabilities":{{"canDownload":{}}}}}"#,
            self.metadata.size,
            self.mode != 20,
        );
        let checked =
            drive_exact_metadata::parse(json.as_bytes(), fixture_file(selection), MAX_CIPHERTEXT)?;
        Ok(Metadata {
            selection,
            version: checked.version,
            size: checked.size,
            digest: checked.digest,
        })
    }

    fn media(&mut self, selection: Selection) -> Result<Vec<u8>, Failure> {
        if selection != self.metadata.selection {
            return Err(Failure::Denied);
        }
        self.media_reads = self.media_reads.checked_add(1).ok_or(Failure::Corrupted)?;
        Ok(std::mem::take(&mut self.bytes))
    }

    fn cancelled(&self) -> bool {
        (self.mode == 11 && self.media_reads != 0) || (self.mode == 22 && self.metadata_reads == 2)
    }
}

#[derive(Default)]
#[repr(C)]
pub struct ReadResult {
    pub state: i32,
    pub metadata_reads: u32,
    pub media_reads: u32,
    pub retained_peers: u32,
}

fn status(state: ReadState) -> i32 {
    match state {
        ReadState::Deferred => 1,
        ReadState::Unchanged => 2,
        ReadState::Throttled => 3,
        ReadState::Observed(state) => match state {
            State::Pending => 4,
            State::LocalObserved => 5,
            State::Conflict => 6,
            State::Offline => 7,
            State::Denied => 8,
            State::AuthorizationExpired => 9,
            State::Missing => 10,
            State::Stale => 11,
            State::BindingMismatch => 12,
            State::UnknownLineage => 13,
            State::Corrupted => 14,
            State::UnknownOutcome | State::Incomplete | State::Revoked => 15,
        },
    }
}

fn verified_peer(
    peer: Option<&SyntheticEditor>,
    local: &crate::sync::Pending,
) -> io::Result<Snapshot> {
    let peer = peer.ok_or_else(|| io::Error::other("fixture peer required"))?;
    let branch = Journal::new(&peer.workspace).load(local.binding)?;
    if branch.pending.base != local.base
        || sync_adapter::saved_bytes(peer)? != branch.pending.candidate.bytes
    {
        return Err(io::Error::other("fixture peer provenance differs"));
    }
    Ok(branch.pending.candidate)
}

#[no_mangle]
/// # Safety
/// Non-null editor and result point to disjoint live aligned initialized objects with
/// exclusive access throughout the call. A non-null peer points to a separate live aligned
/// SyntheticEditor for a shared immutable borrow, disjoint from editor and result, and cannot
/// be mutated or closed concurrently. No pointers are retained.
pub unsafe extern "C" fn commonsafe_synthetic_read_fixture(
    editor: *mut SyntheticEditor,
    peer: *const SyntheticEditor,
    session: u64,
    event: u32,
    mode: u32,
    now: u64,
    version: u64,
    result: *mut ReadResult,
) -> i32 {
    if std::ptr::eq(editor.cast_const(), peer) {
        return 0;
    }
    // SAFETY: Caller provides separate live aligned writable editor/result objects with exclusive
    // access for this call; null rejected by as_mut.
    let (Some(editor), Some(result)) = (unsafe { editor.as_mut() }, unsafe { result.as_mut() })
    else {
        return 0;
    };
    *result = ReadResult::default();
    if session == 0 || editor.session != session {
        result.state = 11;
        return 1;
    }
    let event = match event {
        0 => Event::Open,
        1 => Event::Resume,
        2 => Event::Reconnect,
        3 => Event::Tick,
        _ => return 0,
    };
    if mode > 22 {
        return 0;
    }

    let run = (|| -> io::Result<()> {
        let workspace = Workspace::reopen_synthetic(editor.workspace.path())?;
        let journal = Journal::new(&workspace);
        let binding = sync_adapter::binding(editor.fixture);
        let mut local = journal.load(binding)?;
        let pending = local.pending.clone();
        if pending.base.bytes != editor.fixture.bytes()
            || sync_adapter::saved_bytes(editor)? != pending.candidate.bytes
        {
            return Err(io::Error::other("local fixture differs"));
        }
        let selection = Selection {
            binding,
            file: binding.vault,
        };
        let known = if mode == 2 {
            // SAFETY: This mode uses an optional separate live aligned peer only as a shared
            // borrow; the caller guarantees its lifetime and disjointness and as_ref rejects
            // null.
            Some(verified_peer(unsafe { peer.as_ref() }, &pending)?)
        } else {
            None
        };
        let bytes = match (mode, &known) {
            (1, _) => pending.candidate.bytes.clone(),
            (2, Some(snapshot)) => snapshot.bytes.clone(),
            (3, _) => b"untrusted opaque fixture bytes".to_vec(),
            _ => pending.base.bytes.clone(),
        };
        let mut transport = FixtureReply {
            metadata: Metadata {
                selection,
                version,
                size: bytes.len(),
                digest: Sha256::digest(&bytes).into(),
            },
            bytes,
            mode,
            metadata_reads: 0,
            media_reads: 0,
        };
        if mode == 12 {
            transport.metadata.digest[0] ^= 1;
        }
        let mut requested = selection;
        if mode == 14 {
            requested.binding.account[0] ^= 1;
        }
        let lifecycle = editor
            .read_lifecycle
            .get_or_insert_with(|| Lifecycle::new(selection));
        let state = lifecycle.poll(
            &mut local,
            Poll {
                selection: requested,
                exact_file_scope: mode != 15,
                event,
                now,
                known_peer: known.as_ref(),
            },
            &mut transport,
            |peers| journal.keep_conflicts(&pending, peers),
        )?;
        *result = ReadResult {
            state: status(state),
            metadata_reads: transport.metadata_reads,
            media_reads: transport.media_reads,
            retained_peers: u32::try_from(local.peers.len()).map_err(io::Error::other)?,
        };
        Ok(())
    })();
    i32::from(run.is_ok())
}
