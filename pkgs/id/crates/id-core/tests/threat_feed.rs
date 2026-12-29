//! Threat-list feeds (#22850): the codec, the subscriber's validity gate,
//! forks, rotation, revocation, staleness, and the §6 decision table,
//! with the §9 oracles as property tests.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_core::threat_feed::{
    Action, Entry, EntryId, FeedDelta, FeedError, FeedHead, FeedObject as _, FeedParams, Reason,
    Signed, Subject, canonical_domain, set_hash,
};
use id_core::threat_feed_state::{
    Applied, Caps, FeedPublisher, FeedState, Liveness, LocalAction, LocalLists, LocalRule, Mode,
    Rule, Subscription, Update, Why, decide,
};
use proptest::prelude::*;

const HOUR: u64 = 3600;
const T0: u64 = 1_800_000_000;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn params(name: &str) -> FeedParams {
    FeedParams {
        author: [0; 32],
        name: name.to_owned(),
        protocol: 1,
        cadence_seconds: HOUR,
        retire_after_seconds: 30 * 24 * HOUR,
        default_ttl_seconds: 7 * 24 * HOUR,
    }
}

fn new_feed(seed: u8, name: &str) -> FeedPublisher {
    FeedPublisher::new(key(seed), params(name)).unwrap()
}

fn subscribe(publisher: &FeedPublisher, seed: u8) -> FeedState {
    FeedState::subscribe(
        &publisher.genesis().unwrap(),
        key(seed).verifying_key().to_bytes(),
        Caps::default(),
    )
    .unwrap()
}

fn domain(name: &str) -> Subject {
    Subject::domain(name).unwrap()
}

fn listing(subject: Subject, action: Action, listed_at: u64) -> Entry {
    Entry {
        subject,
        action,
        reason: Reason::Phishing,
        evidence: vec!["report:1".to_owned()],
        exact: false,
        listed_at,
        expires_at: listed_at + 7 * 24 * HOUR,
    }
}

fn push(
    state: &mut FeedState,
    publisher: &mut FeedPublisher,
    adds: Vec<Entry>,
    removes: Vec<EntryId>,
    at: u64,
) {
    let (head, delta) = publisher.delta(adds, removes, at).unwrap();
    assert_eq!(
        state.apply(Update::Delta {
            head: &head,
            delta: &delta
        }),
        Ok(Applied::Advanced(publisher.seq()))
    );
}

fn subscription(publisher: &FeedPublisher, seed: u8, rank: u32) -> Subscription {
    Subscription {
        feed: publisher.feed(),
        author_key: key(seed).verifying_key().to_bytes(),
        actions: BTreeMap::from([
            (Action::Block, LocalAction::Block),
            (Action::Quarantine, LocalAction::Quarantine),
            (Action::Flag, LocalAction::Flag),
        ]),
        rank,
        mode: Mode::Enforce,
        locally_revoked: false,
    }
}

#[test]
fn domains_canonicalize_and_refuse_urls() {
    assert_eq!(canonical_domain("Example.COM.").unwrap(), "example.com");
    assert_eq!(canonical_domain("bücher.de").unwrap(), "xn--bcher-kva.de");
    for bad in [
        "",
        ".",
        "https://example.com",
        "example.com:443",
        "a..b",
        "user@example.com",
        "-a.com",
        "a b.com",
    ] {
        assert!(canonical_domain(bad).is_err(), "{bad} should be refused");
    }
}

#[test]
fn a_domain_listing_covers_subdomains_unless_exact() {
    let listed = domain("evil.example");
    assert!(listed.covers(false, &domain("evil.example")));
    assert!(listed.covers(false, &domain("a.b.evil.example")));
    assert!(!listed.covers(false, &domain("notevil.example")));
    assert!(!listed.covers(true, &domain("a.evil.example")));
    assert!(!Subject::content(b"x").covers(false, &Subject::content(b"y")));
    assert!(Subject::Principal([7; 32]).covers(false, &Subject::Principal([7; 32])));
}

#[test]
fn entries_round_trip_and_enforce_their_rules() {
    let entry = listing(domain("evil.example"), Action::Block, T0);
    let bytes = entry.canonical_bytes().unwrap();
    let back =
        Entry::from_value(&id_core::canonical_cbor::decode_canonical(&bytes).unwrap()).unwrap();
    assert_eq!(back, entry);
    assert_eq!(back.id().unwrap(), entry.id().unwrap());

    let mut no_evidence = entry.clone();
    no_evidence.evidence.clear();
    assert!(matches!(no_evidence.check(), Err(FeedError::Entry(_))));
    no_evidence.action = Action::Flag;
    assert!(no_evidence.check().is_ok());
    no_evidence.reason = Reason::Other;
    assert!(no_evidence.check().is_err());

    let mut csam = entry.clone();
    csam.reason = Reason::CsamHash;
    assert!(csam.check().is_err());
    csam.subject = Subject::content(b"bad");
    assert!(csam.check().is_ok());

    let mut backwards = entry;
    backwards.expires_at = backwards.listed_at;
    assert!(backwards.check().is_err());
}

#[test]
fn an_unknown_reason_is_stored_and_enforced_as_flag() {
    let mut entry = listing(domain("evil.example"), Action::Block, T0);
    entry.reason = Reason::Unknown("deepfake".to_owned());
    let bytes = entry.canonical_bytes().unwrap();
    let back =
        Entry::from_value(&id_core::canonical_cbor::decode_canonical(&bytes).unwrap()).unwrap();
    assert_eq!(back.enforced_action(), Action::Flag);
}

#[test]
fn signed_objects_round_trip_and_bind_their_key() {
    let mut publisher = new_feed(1, "scams");
    let (head, _delta) = publisher
        .delta(
            vec![listing(domain("evil.example"), Action::Block, T0)],
            vec![],
            T0,
        )
        .unwrap();
    let bytes = head.to_bytes().unwrap();
    let back = Signed::<FeedHead>::from_bytes(&bytes).unwrap();
    assert_eq!(back, head);
    assert!(back.verify(&key(1).verifying_key().to_bytes()).is_ok());
    assert_eq!(
        back.verify(&key(2).verifying_key().to_bytes()),
        Err(FeedError::Signature)
    );

    let mut tampered = back;
    tampered.body.entry_count += 1;
    assert_eq!(
        tampered.verify(&key(1).verifying_key().to_bytes()),
        Err(FeedError::Signature)
    );
}

#[test]
fn a_genesis_must_be_signed_by_the_pinned_key() {
    let publisher = new_feed(1, "scams");
    let genesis = publisher.genesis().unwrap();
    assert_eq!(
        FeedState::subscribe(&genesis, key(2).verifying_key().to_bytes(), Caps::default()).err(),
        Some(FeedError::KeyMismatch)
    );
    let mut newer = genesis;
    newer.body.protocol = 2;
    assert_eq!(
        FeedState::subscribe(&newer, key(1).verifying_key().to_bytes(), Caps::default()).err(),
        Some(FeedError::Protocol(2))
    );
}

#[test]
fn deltas_apply_in_order_and_converge_on_the_set_hash() {
    let mut publisher = new_feed(1, "scams");
    let mut state = subscribe(&publisher, 1);
    let a = listing(domain("a.example"), Action::Block, T0);
    let b = listing(domain("b.example"), Action::Flag, T0);
    push(
        &mut state,
        &mut publisher,
        vec![a.clone(), b.clone()],
        vec![],
        T0,
    );
    push(
        &mut state,
        &mut publisher,
        vec![],
        vec![a.id().unwrap()],
        T0 + HOUR,
    );
    assert_eq!(state.entries().count(), 1);
    assert_eq!(state.current_set_hash(), set_hash([&b.id().unwrap()]));
    assert_eq!(state.last_head().unwrap().seq, 2);
}

#[test]
fn reapplying_a_head_is_a_no_op() {
    let mut publisher = new_feed(1, "scams");
    let mut state = subscribe(&publisher, 1);
    let (head, delta) = publisher
        .delta(
            vec![listing(domain("a.example"), Action::Block, T0)],
            vec![],
            T0,
        )
        .unwrap();
    let update = Update::Delta {
        head: &head,
        delta: &delta,
    };
    assert_eq!(state.apply(update), Ok(Applied::Advanced(1)));
    let before = state.current_set_hash();
    assert_eq!(state.apply(update), Ok(Applied::AlreadyApplied));
    assert_eq!(state.current_set_hash(), before);
}

#[test]
fn bad_updates_are_refused_whole_and_counted() {
    let mut publisher = new_feed(1, "scams");
    let mut state = subscribe(&publisher, 1);
    push(
        &mut state,
        &mut publisher,
        vec![listing(domain("a.example"), Action::Block, T0)],
        vec![],
        T0,
    );
    let good = state.current_set_hash();

    // A gap: skip seq 2.
    let _skipped = publisher.delta(vec![], vec![], T0 + HOUR).unwrap();
    let (head3, delta3) = publisher.delta(vec![], vec![], T0 + 2 * HOUR).unwrap();
    assert_eq!(
        state.apply(Update::Delta {
            head: &head3,
            delta: &delta3
        }),
        Err(FeedError::SeqGap {
            expected: 2,
            got: 3
        })
    );

    // A head signed by the wrong key.
    let mut forger = new_feed(9, "scams");
    let (forged, forged_delta) = forger
        .delta(
            vec![listing(domain("x.example"), Action::Block, T0)],
            vec![],
            T0,
        )
        .unwrap();
    assert_eq!(
        state.apply(Update::Delta {
            head: &forged,
            delta: &forged_delta
        }),
        Err(FeedError::WrongFeed)
    );

    // A delta that is not the one the head names.
    let mut other = new_feed(1, "scams");
    let _first = other
        .delta(
            vec![listing(domain("a.example"), Action::Block, T0)],
            vec![],
            T0,
        )
        .unwrap();
    let (head2, delta2) = other.delta(vec![], vec![], T0 + HOUR).unwrap();
    let mut wrong = delta2.clone();
    wrong
        .adds
        .push(listing(domain("z.example"), Action::Block, T0));
    assert_eq!(
        state.apply(Update::Delta {
            head: &head2,
            delta: &wrong
        }),
        Err(FeedError::ObjectMismatch("delta"))
    );
    assert_eq!(state.failures(), 2);
    assert!(!state.forced_advisory());

    // A third refusal forces advisory; a clean head clears it.
    assert!(
        state
            .apply(Update::Delta {
                head: &head3,
                delta: &delta3
            })
            .is_err()
    );
    assert!(state.forced_advisory());
    assert_eq!(state.current_set_hash(), good);
    assert_eq!(
        state.apply(Update::Delta {
            head: &head2,
            delta: &delta2
        }),
        Ok(Applied::Advanced(2))
    );
    assert_eq!(state.failures(), 0);
}

#[test]
fn a_set_hash_or_count_mismatch_is_refused() {
    let mut publisher = new_feed(1, "scams");
    let mut state = subscribe(&publisher, 1);
    let (head, delta) = publisher
        .delta(
            vec![listing(domain("a.example"), Action::Block, T0)],
            vec![],
            T0,
        )
        .unwrap();
    let mut lying = head.body.clone();
    lying.set_hash = [0; 32];
    let lying = Signed::sign(lying, &key(1)).unwrap();
    assert_eq!(
        state.apply(Update::Delta {
            head: &lying,
            delta: &delta
        }),
        Err(FeedError::SetHash)
    );
    let mut miscounted = head.body;
    miscounted.entry_count = 5;
    let miscounted = Signed::sign(miscounted, &key(1)).unwrap();
    assert_eq!(
        state.apply(Update::Delta {
            head: &miscounted,
            delta: &delta
        }),
        Err(FeedError::EntryCount)
    );
    assert_eq!(state.entries().count(), 0);
    assert!(state.is_suspect());
}

#[test]
fn caps_refuse_a_flooding_delta() {
    let mut publisher = new_feed(1, "scams");
    let genesis = publisher.genesis().unwrap();
    let caps = Caps {
        max_entries: 10,
        max_adds_per_delta: 2,
    };
    let mut state =
        FeedState::subscribe(&genesis, key(1).verifying_key().to_bytes(), caps).unwrap();
    let adds = (0..3)
        .map(|n| listing(domain(&format!("s{n}.example")), Action::Flag, T0))
        .collect();
    let (head, delta) = publisher.delta(adds, vec![], T0).unwrap();
    assert_eq!(
        state.apply(Update::Delta {
            head: &head,
            delta: &delta
        }),
        Err(FeedError::Cap("adds per delta"))
    );
}

#[test]
fn a_snapshot_jumps_a_gap_and_sets_the_state_exactly() {
    let mut publisher = new_feed(1, "scams");
    let mut state = subscribe(&publisher, 1);
    push(
        &mut state,
        &mut publisher,
        vec![listing(domain("a.example"), Action::Block, T0)],
        vec![],
        T0,
    );
    let b = listing(domain("b.example"), Action::Block, T0);
    let _missed = publisher.delta(vec![b.clone()], vec![], T0 + HOUR).unwrap();
    let (head, snapshot) = publisher.snapshot(T0 + 2 * HOUR).unwrap();
    assert_eq!(
        state.apply(Update::Snapshot {
            head: &head,
            snapshot: &snapshot
        }),
        Ok(Applied::Advanced(3))
    );
    assert_eq!(state.entries().count(), 2);
    let (head4, delta4) = publisher
        .delta(vec![], vec![b.id().unwrap()], T0 + 3 * HOUR)
        .unwrap();
    assert_eq!(
        state.apply(Update::Delta {
            head: &head4,
            delta: &delta4
        }),
        Ok(Applied::Advanced(4))
    );
    assert_eq!(state.entries().count(), 1);
}

fn fork_pair() -> (FeedPublisher, FeedPublisher, FeedState, Entry, Entry) {
    let mut ours = new_feed(1, "scams");
    let mut theirs = new_feed(1, "scams");
    let mut state = subscribe(&ours, 1);
    let base = listing(domain("base.example"), Action::Flag, T0);
    let (head1, delta1) = ours.delta(vec![base.clone()], vec![], T0).unwrap();
    let _same = theirs.delta(vec![base], vec![], T0).unwrap();
    state
        .apply(Update::Delta {
            head: &head1,
            delta: &delta1,
        })
        .unwrap();
    let a = listing(domain("ours.example"), Action::Block, T0);
    let b = listing(domain("theirs.example"), Action::Block, T0);
    push(&mut state, &mut ours, vec![a.clone()], vec![], T0 + HOUR);
    (ours, theirs, state, a, b)
}

#[test]
fn a_fork_freezes_at_the_last_common_head() {
    let (_ours, mut theirs, mut state, a, b) = fork_pair();
    let (other2, other_delta) = theirs.delta(vec![b], vec![], T0 + HOUR).unwrap();
    let ours2 = state.last_head().unwrap().id;
    assert_eq!(
        state.apply(Update::Delta {
            head: &other2,
            delta: &other_delta
        }),
        Err(FeedError::Fork(2))
    );
    let fork = state.fork().unwrap();
    assert!(fork.rolled_back);
    assert_eq!(state.last_head().unwrap().seq, 1);
    assert!(state.entries().all(|(id, _)| *id != a.id().unwrap()));
    // Nothing applies while frozen.
    let (head3, delta3) = theirs.delta(vec![], vec![], T0 + 2 * HOUR).unwrap();
    assert_eq!(
        state.apply(Update::Delta {
            head: &head3,
            delta: &delta3
        }),
        Err(FeedError::Frozen)
    );
    // The pack picks their branch: ours is refused, theirs applies.
    assert!(state.resolve_fork(other2.id().unwrap()).is_ok());
    assert_ne!(ours2, other2.id().unwrap());
    assert_eq!(
        state.apply(Update::Delta {
            head: &other2,
            delta: &other_delta
        }),
        Ok(Applied::Advanced(2))
    );
    assert_eq!(
        state.apply(Update::Delta {
            head: &head3,
            delta: &delta3
        }),
        Ok(Applied::Advanced(3))
    );
}

#[test]
fn a_fork_decision_must_name_a_branch() {
    let (_ours, mut theirs, mut state, _a, b) = fork_pair();
    let (other2, other_delta) = theirs.delta(vec![b], vec![], T0 + HOUR).unwrap();
    let _fork = state.apply(Update::Delta {
        head: &other2,
        delta: &other_delta,
    });
    assert!(matches!(
        state.resolve_fork(id_core::threat_feed::HeadId([3; 32])),
        Err(FeedError::Decision(_))
    ));
}

#[test]
fn rotation_hands_signing_to_the_successor() {
    let mut publisher = new_feed(1, "scams");
    let mut state = subscribe(&publisher, 1);
    push(&mut state, &mut publisher, vec![], vec![], T0);
    let rotate = publisher.rotate(key(2)).unwrap();
    assert_eq!(state.apply(Update::Rotate(&rotate)), Ok(Applied::Rotated));
    assert_eq!(state.key_for(2), key(2).verifying_key().to_bytes());
    push(
        &mut state,
        &mut publisher,
        vec![listing(domain("a.example"), Action::Block, T0)],
        vec![],
        T0 + HOUR,
    );

    // The old key can no longer sign heads.
    let delta3 = FeedDelta {
        feed: publisher.feed(),
        seq: 3,
        adds: vec![],
        removes: vec![],
    };
    let forged = Signed::sign(
        FeedHead {
            feed: publisher.feed(),
            seq: 3,
            prev: Some(state.last_head().unwrap().id),
            issued_at: T0 + 2 * HOUR,
            expires_at: T0 + 5 * HOUR,
            snapshot: None,
            delta: Some(delta3.content_hash().unwrap()),
            entry_count: 1,
            set_hash: state.current_set_hash(),
        },
        &key(1),
    )
    .unwrap();
    assert_eq!(
        state.apply(Update::Delta {
            head: &forged,
            delta: &delta3
        }),
        Err(FeedError::Signature)
    );
}

#[test]
fn revocation_stops_enforcement_and_further_updates() {
    let mut publisher = new_feed(1, "scams");
    let mut state = subscribe(&publisher, 1);
    push(
        &mut state,
        &mut publisher,
        vec![listing(domain("a.example"), Action::Block, T0)],
        vec![],
        T0,
    );
    let sub = subscription(&publisher, 1, 1);
    let blocked = decide(
        &domain("a.example"),
        T0 + 1,
        &LocalLists::default(),
        &[(&sub, &state)],
        LocalAction::Allow,
    );
    assert_eq!(blocked.action, LocalAction::Block);
    let revoke = publisher.revoke().unwrap();
    assert_eq!(state.apply(Update::Revoke(&revoke)), Ok(Applied::Revoked));
    let after = decide(
        &domain("a.example"),
        T0 + 1,
        &LocalLists::default(),
        &[(&sub, &state)],
        LocalAction::Allow,
    );
    assert_eq!(after.action, LocalAction::Allow);
    let (head, delta) = publisher.delta(vec![], vec![], T0 + HOUR).unwrap();
    assert_eq!(
        state.apply(Update::Delta {
            head: &head,
            delta: &delta
        }),
        Err(FeedError::Revoked)
    );
}

#[test]
fn liveness_moves_fresh_stale_retired() {
    let mut publisher = new_feed(1, "scams");
    let mut state = subscribe(&publisher, 1);
    assert_eq!(state.liveness(T0), None);
    push(&mut state, &mut publisher, vec![], vec![], T0);
    assert_eq!(state.liveness(T0 + 3 * HOUR), Some(Liveness::Fresh));
    assert_eq!(state.liveness(T0 + 3 * HOUR + 1), Some(Liveness::Stale));
    assert_eq!(
        state.liveness(T0 + 30 * 24 * HOUR + 1),
        Some(Liveness::Retired)
    );
}

struct World {
    publishers: Vec<FeedPublisher>,
    states: Vec<FeedState>,
    subs: Vec<Subscription>,
}

impl World {
    fn new(ranks: &[u32]) -> Self {
        let mut world = Self {
            publishers: Vec::new(),
            states: Vec::new(),
            subs: Vec::new(),
        };
        for (n, rank) in ranks.iter().enumerate() {
            let seed = u8::try_from(n + 1).unwrap();
            let publisher = new_feed(seed, &format!("feed{n}"));
            world.states.push(subscribe(&publisher, seed));
            world.subs.push(subscription(&publisher, seed, *rank));
            world.publishers.push(publisher);
        }
        world
    }

    fn list(&mut self, feed: usize, entries: Vec<Entry>, at: u64) {
        push(
            &mut self.states[feed],
            &mut self.publishers[feed],
            entries,
            vec![],
            at,
        );
    }

    fn decide(
        &self,
        subject: &Subject,
        now: u64,
        local: &LocalLists,
    ) -> id_core::threat_feed_state::Decision {
        let pairs: Vec<_> = self.subs.iter().zip(&self.states).collect();
        decide(subject, now, local, &pairs, LocalAction::Allow)
    }
}

#[test]
fn local_lists_beat_every_feed() {
    let mut world = World::new(&[10]);
    world.list(
        0,
        vec![listing(domain("evil.example"), Action::Block, T0)],
        T0,
    );
    let exempt = LocalLists {
        exemptions: vec![LocalRule {
            subject: domain("evil.example"),
            exact: true,
        }],
        overrides: vec![],
    };
    let decision = world.decide(&domain("evil.example"), T0, &exempt);
    assert_eq!(
        (decision.action, decision.why),
        (LocalAction::Allow, Why::Exempted(0))
    );
    let overridden = LocalLists {
        exemptions: vec![],
        overrides: vec![(
            LocalRule {
                subject: domain("example"),
                exact: false,
            },
            LocalAction::Quarantine,
        )],
    };
    let decision = world.decide(&domain("evil.example"), T0, &overridden);
    assert_eq!(
        (decision.action, decision.why),
        (LocalAction::Quarantine, Why::Overridden(0))
    );
}

#[test]
fn rank_then_strength_then_earliest_decide() {
    let mut world = World::new(&[5, 9, 9]);
    world.list(0, vec![listing(domain("x.example"), Action::Block, T0)], T0);
    world.list(1, vec![listing(domain("x.example"), Action::Flag, T0)], T0);
    world.list(
        2,
        vec![listing(domain("x.example"), Action::Quarantine, T0 + 1)],
        T0 + 1,
    );
    let decision = world.decide(&domain("x.example"), T0 + 2, &LocalLists::default());
    let Why::Feed(hit) = decision.why else {
        panic!("a feed should decide");
    };
    assert_eq!(hit.feed, world.publishers[2].feed());
    assert_eq!(hit.rule, Rule::Strength);
    assert_eq!(decision.action, LocalAction::Quarantine);
    assert_eq!(
        decision.disagreeing,
        vec![Action::Block, Action::Quarantine, Action::Flag]
    );

    let mut tie = World::new(&[1, 1]);
    tie.list(
        0,
        vec![listing(domain("y.example"), Action::Block, T0 + 5)],
        T0 + 5,
    );
    tie.list(
        1,
        vec![listing(domain("y.example"), Action::Block, T0)],
        T0 + 5,
    );
    let Why::Feed(hit) = tie
        .decide(&domain("y.example"), T0 + 6, &LocalLists::default())
        .why
    else {
        panic!("a feed should decide");
    };
    assert_eq!(
        (hit.feed, hit.rule),
        (tie.publishers[1].feed(), Rule::Earliest)
    );
}

#[test]
fn a_stale_feed_never_beats_a_fresh_one() {
    let mut world = World::new(&[9, 1]);
    world.list(0, vec![listing(domain("x.example"), Action::Block, T0)], T0);
    let later = T0 + 10 * HOUR;
    world.list(
        1,
        vec![listing(domain("x.example"), Action::Flag, later)],
        later,
    );
    let decision = world.decide(&domain("x.example"), later + 1, &LocalLists::default());
    let Why::Feed(hit) = decision.why else {
        panic!("a feed should decide");
    };
    assert_eq!(
        (hit.feed, hit.rule),
        (world.publishers[1].feed(), Rule::Freshness)
    );
}

#[test]
fn a_clear_suppresses_only_from_a_strictly_higher_rank() {
    let target = listing(domain("x.example"), Action::Block, T0);
    let clear = Entry::clear(domain("x.example"), target.id().unwrap(), T0, T0 + HOUR);
    assert_eq!(clear.cleared_entry(), Some(target.id().unwrap()));

    let mut higher = World::new(&[1, 2]);
    higher.list(0, vec![target.clone()], T0);
    higher.list(1, vec![clear.clone()], T0);
    let decision = higher.decide(&domain("x.example"), T0 + 1, &LocalLists::default());
    assert_eq!(decision.action, LocalAction::Allow);
    assert_eq!(decision.suppressed, vec![target.id().unwrap()]);

    let mut equal = World::new(&[1, 1]);
    equal.list(0, vec![target], T0);
    equal.list(1, vec![clear], T0);
    let decision = equal.decide(&domain("x.example"), T0 + 1, &LocalLists::default());
    assert_eq!(decision.action, LocalAction::Block);
    assert_eq!(
        decision.suppressed,
        [] as [id_core::threat_feed::EntryId; 0]
    );
}

#[test]
fn advisory_feeds_surface_without_enforcing_and_mappings_apply() {
    let mut world = World::new(&[1, 1]);
    world.subs[0].mode = Mode::Advisory;
    world.subs[1].actions = BTreeMap::from([(Action::Block, LocalAction::Quarantine)]);
    world.list(0, vec![listing(domain("x.example"), Action::Block, T0)], T0);
    world.list(1, vec![listing(domain("x.example"), Action::Block, T0)], T0);
    let decision = world.decide(&domain("x.example"), T0 + 1, &LocalLists::default());
    assert_eq!(decision.action, LocalAction::Quarantine);
    assert_eq!(decision.advisory.len(), 1);
    world.subs[1].actions.clear();
    assert_eq!(
        world
            .decide(&domain("x.example"), T0 + 1, &LocalLists::default())
            .action,
        LocalAction::Flag
    );
}

#[test]
fn expired_entries_and_unmatched_subjects_fall_to_the_default() {
    let mut world = World::new(&[1]);
    let mut short = listing(domain("x.example"), Action::Block, T0);
    short.expires_at = T0 + 10;
    world.list(0, vec![short], T0);
    let decision = world.decide(&domain("x.example"), T0 + 10, &LocalLists::default());
    assert_eq!(
        (decision.action, decision.why),
        (LocalAction::Allow, Why::Default)
    );
    let decision = world.decide(&domain("other.example"), T0 + 1, &LocalLists::default());
    assert_eq!(decision.why, Why::Default);
}

#[derive(Debug, Clone)]
enum Op {
    Add(u8),
    Remove(usize),
    Snapshot,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        4 => any::<u8>().prop_map(Op::Add),
        2 => any::<usize>().prop_map(Op::Remove),
        1 => Just(Op::Snapshot),
    ]
}

proptest! {
    /// Oracle 1: after every step the subscriber's set hash equals the
    /// model's, through snapshot jumps.
    #[test]
    fn set_hash_converges_with_the_model(ops in proptest::collection::vec(op(), 1..40)) {
        let mut publisher = new_feed(1, "model");
        let mut state = subscribe(&publisher, 1);
        let mut model: BTreeSet<EntryId> = BTreeSet::new();
        let mut used = BTreeSet::new();
        for (step, op) in ops.into_iter().enumerate() {
            let at = T0 + u64::try_from(step).unwrap();
            match op {
                Op::Add(n) => {
                    if !used.insert(n) {
                        continue;
                    }
                    let entry = listing(domain(&format!("h{n}.example")), Action::Flag, T0);
                    model.insert(entry.id().unwrap());
                    let (head, delta) = publisher.delta(vec![entry], vec![], at).unwrap();
                    let applied = state.apply(Update::Delta { head: &head, delta: &delta });
                    prop_assert!(applied.is_ok());
                }
                Op::Remove(index) => {
                    let Some(id) = model.iter().nth(index % model.len().max(1)).copied() else {
                        continue;
                    };
                    model.remove(&id);
                    let (head, delta) = publisher.delta(vec![], vec![id], at).unwrap();
                    let applied = state.apply(Update::Delta { head: &head, delta: &delta });
                    prop_assert!(applied.is_ok());
                }
                Op::Snapshot => {
                    let (head, snapshot) = publisher.snapshot(at).unwrap();
                    let applied = state.apply(Update::Snapshot { head: &head, snapshot: &snapshot });
                    prop_assert!(applied.is_ok());
                }
            }
            prop_assert_eq!(state.current_set_hash(), set_hash(&model));
        }
    }

    /// Invariant (i): no feed traffic changes the decision for a locally
    /// listed subject.
    #[test]
    fn local_lists_win_whatever_the_feeds_say(actions in proptest::collection::vec(0_u8..3, 1..6), allow in any::<bool>()) {
        let ranks: Vec<u32> = (0..u32::try_from(actions.len()).unwrap()).collect();
        let mut world = World::new(&ranks);
        for (feed, action) in actions.iter().enumerate() {
            let action = [Action::Block, Action::Quarantine, Action::Flag][usize::from(*action)];
            world.list(feed, vec![listing(domain("x.example"), action, T0)], T0);
        }
        let local_action = if allow { LocalAction::Allow } else { LocalAction::Block };
        let local = LocalLists {
            exemptions: vec![],
            overrides: vec![(LocalRule { subject: domain("x.example"), exact: true }, local_action)],
        };
        prop_assert_eq!(world.decide(&domain("x.example"), T0 + 1, &local).action, local_action);
    }

    /// Wire bytes decode only to the object that encoded them.
    #[test]
    fn entry_bytes_round_trip(name in "[a-z]{1,10}", block in any::<bool>(), listed in 0_u64..1_000_000) {
        let action = if block { Action::Block } else { Action::Flag };
        let entry = listing(domain(&format!("{name}.example")), action, listed);
        let bytes = entry.canonical_bytes().unwrap();
        let back = Entry::from_value(&id_core::canonical_cbor::decode_canonical(&bytes).unwrap()).unwrap();
        prop_assert_eq!(back.id().unwrap(), entry.id().unwrap());
    }
}

#[test]
fn delta_and_snapshot_bytes_round_trip() {
    let mut publisher = new_feed(1, "scams");
    let (_head, delta) = publisher
        .delta(
            vec![listing(domain("a.example"), Action::Block, T0)],
            vec![],
            T0,
        )
        .unwrap();
    let back = FeedDelta::from_canonical_bytes(&delta.canonical_bytes().unwrap()).unwrap();
    assert_eq!(back, delta);
    let (_head, snapshot) = publisher.snapshot(T0 + 1).unwrap();
    let back = id_core::threat_feed::FeedSnapshot::from_canonical_bytes(
        &snapshot.canonical_bytes().unwrap(),
    )
    .unwrap();
    assert_eq!(back, snapshot);
}
