use super::*;

fn id(i: u8) -> Id {
    [i; 16]
}

fn binding(account: u8) -> Binding {
    Binding {
        account: id(account),
        vault: id(9),
    }
}

fn data(revision: u8, parent: Option<u8>, bytes: &[u8]) -> Snapshot {
    Snapshot::new(id(revision), parent.map(id), bytes.to_vec()).unwrap()
}

fn device(account: u8, edit: u8) -> Coordinator {
    Coordinator::new(
        Pending::new(
            binding(account),
            id(edit + 10),
            data(1, None, b"base"),
            data(edit, Some(1), &[edit]),
        )
        .unwrap(),
        Vec::new(),
    )
    .unwrap()
}

fn siblings(client: &Coordinator, peer: Snapshot) -> Observation {
    Observation::Complete {
        binding: client.pending.binding,
        base: client.pending.base.reference(),
        siblings: vec![peer, client.pending.candidate.clone()],
    }
}

struct Fake(Observation);
impl Transport for Fake {
    fn observe(self, _lookup: Lookup) -> Observation {
        self.0
    }
}

#[test]
fn staged_siblings_survive_and_no_branch_is_promoted() {
    let mut a = device(10, 2);
    let mut b = device(11, 3);
    let mut saves = Vec::new();
    for (client, peer) in [
        (&mut a, data(3, Some(1), &[3])),
        (&mut b, data(2, Some(1), &[2])),
    ] {
        let (ticket, lookup) = client.begin(client.pending.binding).unwrap();
        let receipt = Fake(siblings(client, peer.clone())).observe(lookup);
        let outcome = client
            .finish(ticket, receipt, |peers| {
                saves.push(peers.to_vec());
                Ok(())
            })
            .unwrap();
        assert_eq!(outcome, State::Conflict);
        assert_eq!(client.pending.base.bytes, b"base");
        assert_eq!(client.peers, [peer]);
    }
    assert_eq!(saves.len(), 2);
    assert_eq!(a.pending.candidate.bytes, [2]);
    assert_eq!(b.pending.candidate.bytes, [3]);
}

#[test]
fn provider_failure_categories_preserve_pending() {
    let mut client = device(10, 2);
    let cases = [
        (Observation::Offline, State::Offline),
        (Observation::Incomplete, State::Incomplete),
        (Observation::UnknownOutcome, State::UnknownOutcome),
        (
            Observation::AuthorizationExpired,
            State::AuthorizationExpired,
        ),
        (Observation::Missing, State::Missing),
        (Observation::Denied, State::Denied),
        (Observation::Revoked, State::Revoked),
        (Observation::Corrupted, State::Corrupted),
    ];
    for (remote, expected) in cases {
        let (ticket, _) = client.begin(binding(10)).unwrap();
        assert_eq!(
            client
                .finish(ticket, remote, |_| panic!("must not persist"))
                .unwrap(),
            expected
        );
        assert_eq!(client.pending.candidate.bytes, [2]);
        assert_eq!(client.pending.base.bytes, b"base");
        assert!(client.peers.is_empty());
    }
}

#[test]
fn stale_or_wrong_binding_does_not_publish() {
    let mut client = device(10, 2);
    assert_eq!(
        client.begin(binding(11)).err(),
        Some(State::BindingMismatch)
    );
    let (cancelled, _) = client.begin(binding(10)).unwrap();
    client.cancel();
    let (locked, _) = client.begin(binding(10)).unwrap();
    client.lock();
    for ticket in [cancelled, locked] {
        let observation = siblings(&client, data(3, Some(1), &[3]));
        assert_eq!(
            client
                .finish(ticket, observation, |_| panic!("stale result"))
                .unwrap(),
            State::Stale
        );
    }
    assert_eq!(client.begin(binding(10)).err(), Some(State::Stale));
}

#[test]
fn unknown_lineage_and_corruption_never_reach_the_journal() {
    let mut client = device(10, 2);
    let mut corrupt = data(3, Some(1), b"peer");
    corrupt.bytes[0] ^= 1;
    for (peer, state) in [
        (data(3, Some(9), b"peer"), State::UnknownLineage),
        (corrupt, State::Corrupted),
    ] {
        let (ticket, _) = client.begin(binding(10)).unwrap();
        let observation = siblings(&client, peer);
        assert_eq!(
            client
                .finish(ticket, observation, |_| panic!("untrusted object"))
                .unwrap(),
            state
        );
    }
    let (ticket, _) = client.begin(binding(10)).unwrap();
    let observation = Observation::Complete {
        binding: binding(11),
        base: client.pending.base.reference(),
        siblings: Vec::new(),
    };
    assert_eq!(
        client
            .finish(ticket, observation, |_| panic!("wrong binding"))
            .unwrap(),
        State::BindingMismatch
    );
}

#[test]
fn failed_persistence_preserves_existing_state_and_duplicate_response_is_idempotent() {
    let mut client = device(10, 2);
    let peer = data(3, Some(1), b"peer");
    let result = siblings(&client, peer.clone());
    let (ticket, _) = client.begin(binding(10)).unwrap();
    assert!(client
        .finish(ticket, result.clone(), |_| Err(io::Error::other(
            "disk full"
        )))
        .is_err());
    assert!(client.peers.is_empty());
    assert_eq!(client.pending.candidate.bytes, [2]);
    let (ticket, _) = client.begin(binding(10)).unwrap();
    assert_eq!(
        client.finish(ticket, result.clone(), |_| Ok(())).unwrap(),
        State::Conflict
    );
    let (ticket, _) = client.begin(binding(10)).unwrap();
    assert_eq!(
        client
            .finish(ticket, result, |_| panic!("duplicate write"))
            .unwrap(),
        State::Conflict
    );
    assert_eq!(client.peers, [peer]);
}

#[test]
fn acknowledged_local_edit_stays_durable_and_disappearing_sibling_is_preserved() {
    let mut client = device(10, 2);
    let peer = data(3, Some(1), b"peer");
    let (ticket, _) = client.begin(binding(10)).unwrap();
    let only_local = Observation::Complete {
        binding: binding(10),
        base: client.pending.base.reference(),
        siblings: vec![client.pending.candidate.clone()],
    };
    assert_eq!(
        client
            .finish(ticket, only_local.clone(), |_| panic!("no conflict"))
            .unwrap(),
        State::LocalObserved
    );
    assert_eq!(client.pending.candidate.bytes, [2]);
    let (ticket, _) = client.begin(binding(10)).unwrap();
    let observation = siblings(&client, peer.clone());
    assert_eq!(
        client.finish(ticket, observation, |_| Ok(())).unwrap(),
        State::Conflict
    );
    let (ticket, _) = client.begin(binding(10)).unwrap();
    assert_eq!(
        client
            .finish(ticket, only_local, |_| panic!("should retain peer"))
            .unwrap(),
        State::Conflict
    );
    assert_eq!(client.peers, [peer]);
}

#[test]
fn account_switch_invalidates_in_flight_observation() {
    let mut client = device(10, 2);
    let (ticket, _) = client.begin(binding(10)).unwrap();
    assert_eq!(
        client.begin(binding(11)).err(),
        Some(State::BindingMismatch)
    );
    let observation = siblings(&client, data(3, Some(1), b"peer"));
    assert_eq!(
        client
            .finish(ticket, observation, |_| panic!("other account"))
            .unwrap(),
        State::Stale
    );
    assert_eq!(client.pending.candidate.bytes, [2]);
}
