//! Metadata-first, fixture-only reconciliation for one explicitly selected file.
use super::{
    Binding, Coordinator, DigestBytes, Id, Observation, Reference, Snapshot, State, MAX_CIPHERTEXT,
};
use sha2::{Digest, Sha256};
use std::io;

const ACTIVE_SECONDS: u64 = 45;
const MAX_BACKOFF: u64 = 60;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Selection {
    pub binding: Binding,
    pub file: Id,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Metadata {
    pub selection: Selection,
    pub version: u64,
    pub size: usize,
    pub digest: DigestBytes,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Event {
    Open,
    Resume,
    Reconnect,
    Tick,
}

#[cfg(all(debug_assertions, target_os = "macos", feature = "synthetic-editor"))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MetadataDecodeCause {
    Io,
    Syntax,
    Data,
    Eof,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Failure {
    Corrupted,
    #[cfg(all(debug_assertions, target_os = "macos", feature = "synthetic-editor"))]
    MetadataDecode(MetadataDecodeCause),
    BindingMismatch,
    Offline,
    Incomplete,
    Denied,
    Expired,
    Missing,
    Throttled,
}

pub(crate) trait ReadOnlyTransport {
    fn metadata(&mut self, selection: Selection) -> Result<Metadata, Failure>;
    fn media(&mut self, selection: Selection) -> Result<Vec<u8>, Failure>;
    fn cancelled(&self) -> bool;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ReadState {
    Deferred,
    Unchanged,
    Observed(State),
    Throttled,
}

pub(crate) struct Poll<'a> {
    pub selection: Selection,
    pub exact_file_scope: bool,
    pub event: Event,
    pub now: u64,
    // Exact, independently verified fixture evidence. This never comes from
    // provider metadata or from the media response.
    pub known_peer: Option<&'a Snapshot>,
}

pub(crate) struct Lifecycle {
    selection: Selection,
    verified: Option<(Metadata, Reference)>,
    next_tick: u64,
    retry_at: u64,
    failures: u32,
    blocked: bool,
    locked: bool,
}

impl Lifecycle {
    pub(crate) fn new(selection: Selection) -> Self {
        Self {
            selection,
            verified: None,
            next_tick: 0,
            retry_at: 0,
            failures: 0,
            blocked: false,
            locked: false,
        }
    }

    pub(crate) fn lock(&mut self) {
        self.verified = None;
        self.locked = true;
    }

    pub(crate) fn poll(
        &mut self,
        local: &mut Coordinator,
        poll: Poll<'_>,
        transport: &mut impl ReadOnlyTransport,
        persist: impl FnOnce(&[Snapshot]) -> io::Result<()>,
    ) -> io::Result<ReadState> {
        if self.locked || transport.cancelled() {
            return Ok(ReadState::Observed(State::Stale));
        }
        if !poll.exact_file_scope {
            return Ok(ReadState::Observed(State::Denied));
        }
        if self.selection != poll.selection
            || local.pending.binding != poll.selection.binding
            || poll.selection.file == [0; 16]
        {
            return Ok(ReadState::Observed(State::BindingMismatch));
        }
        if poll.now < self.retry_at
            || (poll.event == Event::Tick && (self.blocked || poll.now < self.next_tick))
        {
            return Ok(ReadState::Deferred);
        }
        // Reconnect or explicit open/resume can probe access again.
        self.blocked = false;
        self.next_tick = poll.now.saturating_add(ACTIVE_SECONDS);
        let (ticket, lookup) = match local.begin(poll.selection.binding) {
            Ok(started) => started,
            Err(state) => return Ok(ReadState::Observed(state)),
        };
        let result = self.read(local, &poll, transport);
        if transport.cancelled() {
            local.cancel();
            return Ok(ReadState::Observed(State::Stale));
        }
        let (metadata, snapshot) = match result {
            Ok(Some(pair)) => pair,
            Ok(None) => {
                local.cancel();
                self.clear_backoff();
                return Ok(ReadState::Unchanged);
            }
            Err(state) => {
                local.cancel();
                self.delay(state, poll.now);
                return Ok(state);
            }
        };
        let siblings = if snapshot.reference() == lookup.base {
            Vec::new()
        } else {
            vec![snapshot.clone()]
        };
        let state = local.finish(
            ticket,
            Observation::Complete {
                binding: lookup.binding,
                base: lookup.base,
                siblings,
            },
            persist,
        )?;
        if matches!(
            state,
            State::Conflict | State::LocalObserved | State::Pending
        ) {
            self.verified = Some((metadata, snapshot.reference()));
            self.clear_backoff();
        }
        Ok(ReadState::Observed(state))
    }

    fn read(
        &self,
        local: &Coordinator,
        poll: &Poll<'_>,
        transport: &mut impl ReadOnlyTransport,
    ) -> Result<Option<(Metadata, Snapshot)>, ReadState> {
        let before = transport
            .metadata(self.selection)
            .map_err(ReadState::from)?;
        let before = self.check_metadata(before)?;
        if transport.cancelled() {
            return Err(ReadState::Observed(State::Stale));
        }
        let trusted = std::iter::once(&local.pending.base)
            .chain(std::iter::once(&local.pending.candidate))
            .chain(local.peers.iter());
        if let Some((previous, reference)) = self.verified {
            if before.version < previous.version
                || (before.version == previous.version && before != previous)
            {
                return Err(ReadState::Observed(State::Incomplete));
            }
            if before == previous
                && trusted
                    .clone()
                    .any(|snapshot| snapshot.reference() == reference)
            {
                return Ok(None);
            }
        }

        let bytes = transport.media(self.selection).map_err(ReadState::from)?;
        if transport.cancelled() {
            return Err(ReadState::Observed(State::Stale));
        }
        if bytes.len() != before.size {
            return Err(ReadState::Observed(State::Corrupted));
        }
        let digest: DigestBytes = Sha256::digest(&bytes).into();
        if digest != before.digest {
            return Err(ReadState::Observed(State::Corrupted));
        }
        let after = transport
            .metadata(self.selection)
            .map_err(ReadState::from)?;
        if before != self.check_metadata(after)? {
            return Err(ReadState::Observed(State::Incomplete));
        }
        let snapshot = trusted
            .chain(poll.known_peer)
            .find(|snapshot| snapshot.digest == digest && snapshot.bytes == bytes)
            .ok_or(ReadState::Observed(State::UnknownLineage))?;
        // The coordinator checks that any verified peer belongs to this base
        // and retains conflicts before acknowledging the observation.
        Ok(Some((before, snapshot.clone())))
    }

    fn check_metadata(&self, metadata: Metadata) -> Result<Metadata, ReadState> {
        if metadata.selection != self.selection {
            Err(ReadState::Observed(State::BindingMismatch))
        } else if metadata.version == 0 || !(1..=MAX_CIPHERTEXT).contains(&metadata.size) {
            Err(ReadState::Observed(State::Corrupted))
        } else {
            Ok(metadata)
        }
    }

    fn clear_backoff(&mut self) {
        self.retry_at = 0;
        self.failures = 0;
    }

    fn delay(&mut self, state: ReadState, now: u64) {
        if matches!(
            state,
            ReadState::Observed(State::Denied | State::AuthorizationExpired | State::Missing)
        ) {
            self.blocked = true;
            self.verified = None;
        }
        if matches!(
            state,
            ReadState::Throttled | ReadState::Observed(State::Offline | State::Incomplete)
        ) {
            let seconds = (5u64 << self.failures.min(4)).min(MAX_BACKOFF);
            self.failures = self.failures.saturating_add(1);
            self.retry_at = now.saturating_add(seconds);
        }
    }
}

impl From<Failure> for ReadState {
    fn from(error: Failure) -> Self {
        match error {
            Failure::Corrupted => Self::Observed(State::Corrupted),
            #[cfg(all(debug_assertions, target_os = "macos", feature = "synthetic-editor"))]
            Failure::MetadataDecode(_) => Self::Observed(State::Corrupted),
            Failure::BindingMismatch => Self::Observed(State::BindingMismatch),
            Failure::Offline => Self::Observed(State::Offline),
            Failure::Incomplete => Self::Observed(State::Incomplete),
            Failure::Denied => Self::Observed(State::Denied),
            Failure::Expired => Self::Observed(State::AuthorizationExpired),
            Failure::Missing => Self::Observed(State::Missing),
            Failure::Throttled => Self::Throttled,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::Pending;

    const SELECTION: Selection = Selection {
        binding: Binding {
            account: [1; 16],
            vault: [2; 16],
        },
        file: [3; 16],
    };

    fn local() -> io::Result<Coordinator> {
        let pending = Pending::new(
            SELECTION.binding,
            [4; 16],
            Snapshot::new([5; 16], None, b"opaque fixture base".to_vec())?,
            Snapshot::new([6; 16], Some([5; 16]), b"opaque fixture candidate".to_vec())?,
        )?;
        Coordinator::new(pending, vec![])
    }

    struct Fake {
        metadata: Metadata,
        bytes: Vec<u8>,
        reads: (usize, usize),
        counter_overflow: bool,
        failure: Option<Failure>,
        cancel_after_media: bool,
    }

    impl Fake {
        fn new(version: u64, bytes: &[u8]) -> Self {
            Self {
                metadata: Metadata {
                    selection: SELECTION,
                    version,
                    size: bytes.len(),
                    digest: Sha256::digest(bytes).into(),
                },
                bytes: bytes.to_vec(),
                reads: (0, 0),
                counter_overflow: false,
                failure: None,
                cancel_after_media: false,
            }
        }

        fn probe(
            &mut self,
            life: &mut Lifecycle,
            local: &mut Coordinator,
            now: u64,
            peer: Option<&Snapshot>,
        ) -> io::Result<ReadState> {
            self.probe_event(life, local, Event::Reconnect, now, peer)
        }

        fn probe_event(
            &mut self,
            life: &mut Lifecycle,
            local: &mut Coordinator,
            event: Event,
            now: u64,
            peer: Option<&Snapshot>,
        ) -> io::Result<ReadState> {
            let state = life.poll(
                local,
                Poll {
                    selection: SELECTION,
                    exact_file_scope: true,
                    event,
                    now,
                    known_peer: peer,
                },
                self,
                |_| Ok(()),
            );
            self.check_counters()?;
            state
        }

        fn check_counters(&self) -> io::Result<()> {
            if self.counter_overflow {
                return Err(io::Error::other(
                    "Synthetic transport read counters overflowed",
                ));
            }
            Ok(())
        }
    }

    impl ReadOnlyTransport for Fake {
        fn metadata(&mut self, selection: Selection) -> Result<Metadata, Failure> {
            assert_eq!(selection, SELECTION);
            let Some(reads) = self.reads.0.checked_add(1) else {
                self.counter_overflow = true;
                return Err(Failure::Incomplete);
            };
            self.reads.0 = reads;
            self.failure.map_or(Ok(self.metadata), Err)
        }
        fn media(&mut self, selection: Selection) -> Result<Vec<u8>, Failure> {
            assert_eq!(selection, SELECTION);
            let Some(reads) = self.reads.1.checked_add(1) else {
                self.counter_overflow = true;
                return Err(Failure::Incomplete);
            };
            self.reads.1 = reads;
            Ok(self.bytes.clone())
        }
        fn cancelled(&self) -> bool {
            self.cancel_after_media && self.reads.1 > 0
        }
    }

    #[test]
    fn explicit_open_and_resume_probe_blocked_reads_without_rebinding() -> io::Result<()> {
        let mut life = Lifecycle::new(SELECTION);
        let mut local = local()?;
        let expected = local.pending.clone();
        let mut response = Fake::new(2, &expected.base.bytes);

        // An initial open verifies the exact selected file; a premature tick does no I/O.
        assert_eq!(
            response.probe_event(&mut life, &mut local, Event::Open, 0, None)?,
            ReadState::Observed(State::Pending)
        );
        assert_eq!(response.reads, (2, 1));
        assert_eq!(
            response.probe_event(&mut life, &mut local, Event::Tick, 1, None)?,
            ReadState::Deferred
        );
        assert_eq!(response.reads, (2, 1));

        // A resume can detect expired access immediately, even before the next tick.
        response.failure = Some(Failure::Denied);
        assert_eq!(
            response.probe_event(&mut life, &mut local, Event::Resume, 2, None)?,
            ReadState::Observed(State::Denied)
        );
        assert_eq!(response.reads, (3, 1));
        response.failure = None;
        assert_eq!(
            response.probe_event(&mut life, &mut local, Event::Tick, 100, None)?,
            ReadState::Deferred
        );
        assert_eq!(response.reads, (3, 1));

        // Explicit resume probes access again and re-verifies media, not stale metadata.
        assert_eq!(
            response.probe_event(&mut life, &mut local, Event::Resume, 101, None)?,
            ReadState::Observed(State::Pending)
        );
        assert_eq!(response.reads, (5, 2));
        assert_eq!(local.pending, expected);
        assert!(local.peers.is_empty());
        Ok(())
    }

    #[test]
    fn corrupt_and_wrong_binding_transport_failures_do_not_publish() -> io::Result<()> {
        for (failure, expected_state) in [
            (Failure::Corrupted, State::Corrupted),
            (Failure::BindingMismatch, State::BindingMismatch),
        ] {
            let mut life = Lifecycle::new(SELECTION);
            let mut local = local()?;
            let expected = local.pending.clone();
            let mut response = Fake::new(2, &expected.base.bytes);
            response.failure = Some(failure);
            let state = life.poll(
                &mut local,
                Poll {
                    selection: SELECTION,
                    exact_file_scope: true,
                    event: Event::Open,
                    now: 0,
                    known_peer: None,
                },
                &mut response,
                |_| panic!("failed transport must not persist anything"),
            )?;
            response.check_counters()?;
            assert_eq!(state, ReadState::Observed(expected_state));
            assert_eq!(response.reads, (1, 0));
            assert_eq!(local.pending, expected);
            assert!(local.peers.is_empty());
        }
        Ok(())
    }

    #[test]
    fn unchanged_metadata_requires_prior_byte_verification_for_current_selection() -> io::Result<()>
    {
        let mut life = Lifecycle::new(SELECTION);
        let mut local = local()?;
        let mut response = Fake::new(2, &local.pending.base.bytes);
        assert_eq!(
            response.probe(&mut life, &mut local, 0, None)?,
            ReadState::Observed(State::Pending)
        );
        assert_eq!(response.reads, (2, 1));
        assert_eq!(
            response.probe(&mut life, &mut local, 1, None)?,
            ReadState::Unchanged
        );
        assert_eq!(response.reads, (3, 1));
        response.metadata.version = 1;
        assert_eq!(
            response.probe(&mut life, &mut local, 2, None)?,
            ReadState::Observed(State::Incomplete)
        );
        assert_eq!(response.reads, (4, 1));
        let mut restart = Lifecycle::new(SELECTION);
        response.metadata.version = 2;
        assert_eq!(
            response.probe(&mut restart, &mut local, 0, None)?,
            ReadState::Observed(State::Pending)
        );
        assert_eq!(response.reads, (6, 2));
        restart.lock();
        assert_eq!(
            response.probe(&mut restart, &mut local, 1, None)?,
            ReadState::Observed(State::Stale)
        );
        assert_eq!(response.reads, (6, 2));
        Ok(())
    }

    #[test]
    fn changed_response_needs_checked_bytes_lineage_and_retention() -> io::Result<()> {
        let mut life = Lifecycle::new(SELECTION);
        let mut local = local()?;
        let initial = local.pending.clone();
        let peer = Snapshot::new(
            [7; 16],
            Some([5; 16]),
            b"independently verified fixture sibling".to_vec(),
        )?;
        let mut response = Fake::new(2, &peer.bytes);
        assert_eq!(
            response.probe(&mut life, &mut local, 0, None)?,
            ReadState::Observed(State::UnknownLineage)
        );
        assert!(local.peers.is_empty());
        let mut cancelled = Fake::new(2, &peer.bytes);
        cancelled.cancel_after_media = true;
        assert_eq!(
            cancelled.probe(&mut life, &mut local, 1, Some(&peer))?,
            ReadState::Observed(State::Stale)
        );
        assert_eq!(cancelled.reads, (1, 1));
        assert!(local.peers.is_empty());

        let denied = life.poll(
            &mut local,
            Poll {
                selection: SELECTION,
                exact_file_scope: true,
                event: Event::Reconnect,
                now: 2,
                known_peer: Some(&peer),
            },
            &mut response,
            |_| Err(io::Error::other("fixture retention interrupted")),
        );
        response.check_counters()?;
        assert!(denied.is_err() && local.peers.is_empty());
        assert_eq!(
            response.probe(&mut life, &mut local, 3, Some(&peer))?,
            ReadState::Observed(State::Conflict)
        );
        assert_eq!(local.pending, initial);
        assert_eq!(local.peers, [peer]);
        Ok(())
    }

    #[test]
    fn throttle_backoff_is_bounded_and_offline_cache_has_no_rebind() -> io::Result<()> {
        let mut life = Lifecycle::new(SELECTION);
        let mut local = local()?;
        let mut response = Fake::new(1, &local.pending.base.bytes);
        response.failure = Some(Failure::Throttled);
        for (now, delay) in [(0, 5), (5, 10), (15, 20), (35, 40), (75, 60), (135, 60)] {
            assert_eq!(
                response.probe(&mut life, &mut local, now, None)?,
                ReadState::Throttled
            );
            let calls = response.reads;
            assert_eq!(
                response.probe(&mut life, &mut local, now + delay - 1, None)?,
                ReadState::Deferred
            );
            assert_eq!(response.reads, calls);
        }
        let mut other = SELECTION;
        other.binding.account[0] ^= 1;
        let result = life.poll(
            &mut local,
            Poll {
                selection: other,
                exact_file_scope: true,
                event: Event::Reconnect,
                now: 200,
                known_peer: None,
            },
            &mut response,
            |_| Ok(()),
        )?;
        response.check_counters()?;
        assert_eq!(result, ReadState::Observed(State::BindingMismatch));
        assert_eq!(response.reads, (6, 0));
        for failure in [
            Failure::Offline,
            Failure::Denied,
            Failure::Expired,
            Failure::Missing,
            Failure::Incomplete,
        ] {
            let mut restarted = Lifecycle::new(SELECTION);
            response.failure = Some(failure);
            assert_eq!(
                response.probe(&mut restarted, &mut local, 0, None)?,
                failure.into()
            );
            assert_eq!(local.pending.base.bytes, b"opaque fixture base");
            assert_eq!(local.pending.candidate.bytes, b"opaque fixture candidate");
        }
        Ok(())
    }
}
