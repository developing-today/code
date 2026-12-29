//! Property-based tests for [`id_sync::federation::slices::b15_peer_priority`].
//!
//! Covers [`plan`] eligibility gating, duplicate skipping, deterministic
//! priority/position ordering, [`RoutingAdvice`] down-peer deprioritization
//! without eligibility mutation, and [`Search`] local-first, deduplication,
//! limit, exhaustion, and deadline invariants.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, PeerId, RemoteEntry, ResultId, RoutingAdvice, Search, SearchError, SkipReason,
    Source, StopReason, plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b31_peer_classes::{PeerClass, PeerPolicy};
use proptest::prelude::*;

fn peer_id_strategy() -> impl Strategy<Value = PeerId> {
    (0u8..10u8).prop_map(|idx| format!("peer-{idx}"))
}

fn peer_class_strategy() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::SendOnly),
        Just(PeerClass::Unknown),
    ]
}

fn remote_entry_strategy() -> impl Strategy<Value = RemoteEntry> {
    (peer_id_strategy(), any::<u32>())
        .prop_map(|(peer_id, priority)| RemoteEntry { peer_id, priority })
}

fn policy_for(
    peer_id: PeerId,
    class: PeerClass,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id,
        class,
        operations: BTreeSet::new(),
        relay_granted: false,
        scope: "world".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

fn policy_map_strategy() -> impl Strategy<Value = BTreeMap<PeerId, PeerPolicy>> {
    prop::collection::btree_map(
        peer_id_strategy(),
        (
            peer_class_strategy(),
            prop::option::of(0u64..=100u64),
            prop::option::of(0u64..=200u64),
        ),
        0..=10,
    )
    .prop_map(|raw| {
        raw.into_iter()
            .map(|(peer_id, (class, valid_from, expires_at))| {
                let policy = policy_for(peer_id.clone(), class, valid_from, expires_at);
                (peer_id, policy)
            })
            .collect()
    })
}

proptest! {
    #[test]
    fn plan_partitions_remotes_deterministically_and_sorts_by_priority_then_position(
        req_bytes in any::<[u8; 32]>(),
        remotes in prop::collection::vec(remote_entry_strategy(), 0..=16),
        policies in policy_map_strategy(),
        disabled in prop::collection::btree_set(peer_id_strategy(), 0..=5),
        now in 0u64..=200u64,
    ) {
        let req = RequestId(req_bytes);
        let p1 = plan(req, &remotes, &policies, &disabled, None, now);
        let p2 = plan(req, &remotes, &policies, &disabled, None, now);

        prop_assert_eq!(&p1, &p2);
        prop_assert_eq!(p1.request_id, req);
        prop_assert_eq!(p1.eligible_count() + p1.skipped_count(), remotes.len());
        prop_assert_eq!(p1.is_empty(), p1.order.is_empty());

        let mut unique_order = BTreeSet::new();
        for peer in &p1.order {
            prop_assert!(unique_order.insert(peer.clone()));
            prop_assert!(!disabled.contains(peer));
            let Some(policy) = policies.get(peer) else {
                return Err(TestCaseError::fail("eligible peer must have policy"));
            };
            prop_assert!(policy.in_force_at(now));
            prop_assert!(matches!(
                policy.class,
                PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom
            ));
        }

        let mut first_entry: BTreeMap<&str, (u32, usize)> = BTreeMap::new();
        for (pos, entry) in remotes.iter().enumerate() {
            first_entry
                .entry(entry.peer_id.as_str())
                .or_insert((entry.priority, pos));
        }

        let mut keys = Vec::with_capacity(p1.order.len());
        for peer in &p1.order {
            let Some(&sort_key) = first_entry.get(peer.as_str()) else {
                return Err(TestCaseError::fail("eligible peer must exist in remotes"));
            };
            keys.push(sort_key);
        }
        for window in keys.windows(2) {
            if let [a, b] = window {
                prop_assert!(a < b);
            }
        }
    }

    #[test]
    fn routing_advice_only_moves_down_peers_after_up_peers(
        req_bytes in any::<[u8; 32]>(),
        remotes in prop::collection::vec(remote_entry_strategy(), 0..=16),
        policies in policy_map_strategy(),
        disabled in prop::collection::btree_set(peer_id_strategy(), 0..=5),
        down in prop::collection::btree_set(peer_id_strategy(), 0..=5),
        now in 0u64..=200u64,
    ) {
        let req = RequestId(req_bytes);
        let plain = plan(req, &remotes, &policies, &disabled, None, now);
        let advice = RoutingAdvice { down: down.clone() };
        let advised = plan(req, &remotes, &policies, &disabled, Some(&advice), now);

        prop_assert_eq!(advised.skipped, plain.skipped);

        let expected_up: Vec<PeerId> = plain
            .order
            .iter()
            .filter(|peer| !down.contains(*peer))
            .cloned()
            .collect();
        let expected_down: Vec<PeerId> = plain
            .order
            .iter()
            .filter(|peer| down.contains(*peer))
            .cloned()
            .collect();
        let mut expected = expected_up;
        expected.extend(expected_down);
        prop_assert_eq!(advised.order, expected);
    }

    #[test]
    fn search_enforces_local_first_dedup_and_exhaustion(
        req_bytes in any::<[u8; 32]>(),
        peers in prop::collection::btree_set(peer_id_strategy(), 0..=6),
        local_ids in prop::collection::btree_set(any::<ResultId>(), 0..=4),
        remote_ids in prop::collection::vec(prop::collection::btree_set(any::<ResultId>(), 0..=3), 6),
    ) {
        let remotes: Vec<RemoteEntry> = peers
            .iter()
            .enumerate()
            .map(|(idx, peer_id)| RemoteEntry {
                peer_id: peer_id.clone(),
                priority: u32::try_from(idx).unwrap_or(u32::MAX),
            })
            .collect();
        let policies: BTreeMap<PeerId, PeerPolicy> = peers
            .iter()
            .map(|peer_id| {
                (
                    peer_id.clone(),
                    policy_for(peer_id.clone(), PeerClass::FullyTrusted, None, None),
                )
            })
            .collect();
        let p = plan(
            RequestId(req_bytes),
            &remotes,
            &policies,
            &BTreeSet::new(),
            None,
            10,
        );
        let eligible_len = p.eligible_count();

        let mut search = Search::new(p, 100, false, 1_000);
        prop_assert_eq!(search.next(10), Err(SearchError::LocalNotFirst));
        prop_assert_eq!(search.record_remote("unknown", Answer::NotFound), Err(SearchError::NotAsked));

        prop_assert_eq!(search.record_local(Answer::Found(local_ids.clone())), Ok(()));
        prop_assert_eq!(
            search.record_local(Answer::NotFound),
            Err(SearchError::LocalAlreadyAnswered)
        );

        let mut expected_ids = local_ids;
        for ids in remote_ids.into_iter().take(eligible_len) {
            let Ok(Next::Ask(peer)) = search.next(20) else {
                return Err(TestCaseError::fail("expected Next::Ask before exhaustion"));
            };
            // Calling next again before recording returns the same pending peer.
            prop_assert_eq!(search.next(25), Ok(Next::Ask(peer.clone())));
            prop_assert_eq!(
                search.record_remote("definitely-not-this-peer", Answer::Failed),
                Err(SearchError::NotAsked)
            );
            expected_ids.extend(ids.iter().copied());
            prop_assert_eq!(search.record_remote(&peer, Answer::Found(ids)), Ok(()));
        }

        prop_assert_eq!(search.next(30), Ok(Next::Stop(StopReason::Exhausted)));
        prop_assert!(search.is_stopped());
        prop_assert_eq!(search.remaining_remotes(), 0);

        let outcome = search.outcome();
        prop_assert!(outcome.is_stopped());
        prop_assert!(!outcome.has_gaps());
        prop_assert_eq!(outcome.result_count(), expected_ids.len());
        for id in &expected_ids {
            prop_assert!(outcome.results.contains_key(id));
        }
        for sources in outcome.results.values() {
            prop_assert!(!sources.is_empty());
            for src in sources {
                prop_assert!(matches!(src, Source::Local | Source::Remote(_)));
            }
        }
    }

    #[test]
    fn search_deadline_marks_pending_peer_failed_and_stops(
        req_bytes in any::<[u8; 32]>(),
        deadline in 10u64..=1_000u64,
    ) {
        let remotes = vec![
            RemoteEntry {
                peer_id: "peer-a".to_owned(),
                priority: 1,
            },
            RemoteEntry {
                peer_id: "peer-b".to_owned(),
                priority: 2,
            },
        ];
        let mut policies = BTreeMap::new();
        policies.insert(
            "peer-a".to_owned(),
            policy_for("peer-a".to_owned(), PeerClass::AcceptSignedFrom, None, None),
        );
        policies.insert(
            "peer-b".to_owned(),
            policy_for("peer-b".to_owned(), PeerClass::AcceptSignedFrom, None, None),
        );
        let p = plan(
            RequestId(req_bytes),
            &remotes,
            &policies,
            &BTreeSet::new(),
            None,
            0,
        );
        let mut search = Search::new(p, 5, true, deadline);
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));
        prop_assert_eq!(search.next(deadline - 1), Ok(Next::Ask("peer-a".to_owned())));
        prop_assert_eq!(search.next(deadline), Ok(Next::Stop(StopReason::Deadline)));

        let outcome = search.outcome();
        prop_assert_eq!(&outcome.failed_at, &vec!["peer-a".to_owned()]);
        prop_assert_eq!(&outcome.not_asked, &vec!["peer-b".to_owned()]);
        prop_assert!(outcome.pending.is_none());
        prop_assert!(outcome.has_gaps());
    }
}

#[test]
fn skip_reason_labels_cover_all_variants() {
    assert_eq!(SkipReason::NoPolicy.as_str(), "no_policy");
    assert_eq!(SkipReason::PolicyNotInForce.as_str(), "policy_not_in_force");
    assert_eq!(
        SkipReason::ClassForbidsQuery.as_str(),
        "class_forbids_query"
    );
    assert_eq!(SkipReason::Disabled.as_str(), "disabled");
    assert_eq!(SkipReason::DuplicateEntry.as_str(), "duplicate_entry");
}
