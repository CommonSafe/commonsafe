#[cfg(test)]
#[path = "sync_tests.rs"]
mod tests;

use sha2::{Digest, Sha256};
use std::io;

pub(super) type Id = [u8; 16];
type DigestBytes = [u8; 32];
pub(super) const MAX_CIPHERTEXT: usize = 128 * 1024;
const MAX_PEERS: usize = 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Binding {
    pub account: Id,
    pub vault: Id,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Reference {
    pub revision: Id,
    digest: DigestBytes,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Snapshot {
    pub revision: Id,
    pub parent: Option<Id>,
    digest: DigestBytes,
    pub bytes: Vec<u8>,
}

impl Snapshot {
    pub(super) fn new(revision: Id, parent: Option<Id>, bytes: Vec<u8>) -> io::Result<Self> {
        if revision == [0; 16]
            || parent == Some([0; 16])
            || bytes.is_empty()
            || bytes.len() > MAX_CIPHERTEXT
        {
            return Err(invalid("invalid snapshot identity or size"));
        }
        let digest = Sha256::digest(&bytes).into();
        Ok(Self {
            revision,
            parent,
            bytes,
            digest,
        })
    }

    pub(super) fn reference(&self) -> Reference {
        Reference {
            revision: self.revision,
            digest: self.digest,
        }
    }

    fn intact(&self) -> bool {
        let digest: DigestBytes = Sha256::digest(&self.bytes).into();
        !self.bytes.is_empty() && self.bytes.len() <= MAX_CIPHERTEXT && digest == self.digest
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Pending {
    pub binding: Binding,
    pub operation: Id,
    pub base: Snapshot,
    pub candidate: Snapshot,
}

impl Pending {
    pub(super) fn new(
        binding: Binding,
        operation: Id,
        base: Snapshot,
        candidate: Snapshot,
    ) -> io::Result<Self> {
        if binding.account == [0; 16]
            || binding.vault == [0; 16]
            || operation == [0; 16]
            || base.parent.is_some()
            || candidate.revision == base.revision
            || candidate.parent != Some(base.revision)
            || !base.intact()
            || !candidate.intact()
        {
            return Err(invalid("invalid or unbound pending operation"));
        }
        Ok(Self {
            binding,
            operation,
            base,
            candidate,
        })
    }

    fn child_state(&self, child: &Snapshot) -> Option<State> {
        if !child.intact() {
            Some(State::Corrupted)
        } else if child.revision == [0; 16]
            || child.revision == self.base.revision
            || child.parent != Some(self.base.revision)
        {
            Some(State::UnknownLineage)
        } else if child.revision == self.candidate.revision && *child != self.candidate {
            Some(State::Corrupted)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) struct Ticket(Id);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Lookup {
    pub binding: Binding,
    pub operation: Id,
    pub base: Reference,
    pub candidate: Reference,
}

// Stage 1 has no real provider. The failure outcomes are exercised by fake
// transport tests and reserved for the later adapter contract.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Clone, Debug)]
pub(super) enum Observation {
    Offline,
    Incomplete,
    UnknownOutcome,
    AuthorizationExpired,
    Missing,
    Denied,
    Revoked,
    Corrupted,
    Complete {
        binding: Binding,
        base: Reference,
        siblings: Vec<Snapshot>,
    },
}

pub(super) trait Transport {
    fn observe(self, lookup: Lookup) -> Observation;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum State {
    Offline,
    Incomplete,
    UnknownOutcome,
    AuthorizationExpired,
    Missing,
    Denied,
    Revoked,
    Corrupted,
    Stale,
    BindingMismatch,
    UnknownLineage,
    Conflict,
    LocalObserved,
    Pending,
}

// Beginning a local observation may fail before a ticket exists. Only public
// state categories cross the lifecycle boundary, while the native synthetic
// bridge can retain this payload-free or OS-error diagnostic internally.
#[derive(Debug)]
pub(super) enum BeginError {
    Locked,
    BindingMismatch,
    Entropy(getrandom::Error),
}

impl BeginError {
    #[cfg(any(test, debug_assertions))]
    pub(super) fn state(&self) -> State {
        match self {
            Self::Locked | Self::Entropy(_) => State::Stale,
            Self::BindingMismatch => State::BindingMismatch,
        }
    }
}

impl std::fmt::Display for BeginError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Locked => "sync coordinator locked",
            Self::BindingMismatch => "sync binding mismatch",
            Self::Entropy(_) => "sync ticket entropy unavailable",
        })
    }
}

impl std::error::Error for BeginError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Entropy(error) => Some(error),
            Self::Locked | Self::BindingMismatch => None,
        }
    }
}

pub(super) struct Coordinator {
    pub pending: Pending,
    pub peers: Vec<Snapshot>,
    active: Option<Ticket>,
    locked: bool,
}

impl Coordinator {
    pub(super) fn new(pending: Pending, peers: Vec<Snapshot>) -> io::Result<Self> {
        if peers.len() > MAX_PEERS
            || peers.iter().enumerate().any(|(index, peer)| {
                pending.child_state(peer).is_some()
                    || peer.revision == pending.candidate.revision
                    || peers
                        .iter()
                        .take(index)
                        .any(|older| older.revision == peer.revision)
            })
        {
            return Err(invalid("invalid recovered conflict"));
        }
        Ok(Self {
            pending,
            peers,
            active: None,
            locked: false,
        })
    }

    #[cfg(any(test, debug_assertions))]
    pub(super) fn begin(&mut self, binding: Binding) -> Result<(Ticket, Lookup), State> {
        self.begin_detailed(binding).map_err(|error| error.state())
    }

    pub(super) fn begin_detailed(
        &mut self,
        binding: Binding,
    ) -> Result<(Ticket, Lookup), BeginError> {
        self.cancel();
        if self.locked {
            return Err(BeginError::Locked);
        }
        if binding != self.pending.binding {
            return Err(BeginError::BindingMismatch);
        }
        let mut nonce = [0; 16];
        getrandom::fill(&mut nonce).map_err(BeginError::Entropy)?;
        let ticket = Ticket(nonce);
        self.active = Some(ticket);
        Ok((
            ticket,
            Lookup {
                binding,
                operation: self.pending.operation,
                base: self.pending.base.reference(),
                candidate: self.pending.candidate.reference(),
            },
        ))
    }

    pub(super) fn cancel(&mut self) {
        self.active = None;
    }

    pub(super) fn lock(&mut self) {
        self.cancel();
        self.locked = true;
    }

    pub(super) fn finish(
        &mut self,
        ticket: Ticket,
        observation: Observation,
        persist_peers: impl FnOnce(&[Snapshot]) -> io::Result<()>,
    ) -> io::Result<State> {
        if self.locked || self.active != Some(ticket) {
            return Ok(State::Stale);
        }
        self.cancel();
        let (binding, base, siblings) = match observation {
            Observation::Offline => return Ok(State::Offline),
            Observation::Incomplete => return Ok(State::Incomplete),
            Observation::UnknownOutcome => return Ok(State::UnknownOutcome),
            Observation::AuthorizationExpired => return Ok(State::AuthorizationExpired),
            Observation::Missing => return Ok(State::Missing),
            Observation::Denied => return Ok(State::Denied),
            Observation::Revoked => return Ok(State::Revoked),
            Observation::Corrupted => return Ok(State::Corrupted),
            Observation::Complete {
                binding,
                base,
                siblings,
            } => (binding, base, siblings),
        };
        if binding != self.pending.binding {
            return Ok(State::BindingMismatch);
        }
        if base != self.pending.base.reference() || siblings.len() > MAX_PEERS + 1 {
            return Ok(State::UnknownLineage);
        }

        let mut retained = self.peers.clone();
        let mut seen_local = false;
        for sibling in siblings {
            if let Some(failure) = self.pending.child_state(&sibling) {
                return Ok(failure);
            }
            if sibling.revision == self.pending.candidate.revision {
                seen_local = true;
                continue;
            }
            match retained
                .iter()
                .find(|peer| peer.revision == sibling.revision)
            {
                Some(peer) if *peer != sibling => return Ok(State::Corrupted),
                Some(_) => {}
                None => retained.push(sibling),
            }
        }
        if retained.len() > MAX_PEERS {
            return Ok(State::UnknownLineage);
        }
        if retained != self.peers {
            persist_peers(&retained)?;
            self.peers = retained;
        }
        Ok(if !self.peers.is_empty() {
            State::Conflict
        } else if seen_local {
            State::LocalObserved
        } else {
            State::Pending
        })
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(any(test, all(target_os = "macos", feature = "synthetic-editor")))]
#[path = "sync_journal.rs"]
pub(super) mod journal;

#[cfg(any(
    test,
    all(debug_assertions, target_os = "macos", feature = "synthetic-editor")
))]
#[path = "sync_read_lifecycle.rs"]
pub(crate) mod read_lifecycle;
