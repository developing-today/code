//! Property-based tests for federation slices B03 (replay guard),
//! B04 (signature suites), and B15 (peer priority & search)
//! (`id-sync` audit batch 20261223-010446, Rank 1).

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use id_sync::federation::slices::b04_signature_suites::{
    SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519_DET_CBOR_V1, SuiteRegistry, known_suite,
    signing_preimage,
};
use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, RoutingAdvice, Search, SearchError, SkipReason, StopReason, plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b31_peer_classes::{PeerClass, PeerPolicy};
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

fn make_policy(
    peer_id: &str,
    class: PeerClass,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: peer_id.to_owned(),
        class,
        operations: BTreeSet::new(),
        relay_granted: false,
        scope: "world".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #[test]
    fn b03_replay_guard_enforces_freshness_monotonicity_replay_conflict_and_capacity(
        id1 in any::<[u8; 32]>().prop_filter("non-zero event id", |b| *b != [0u8; 32]),
        id2 in any::<[u8; 32]>().prop_filter("non-zero event id", |b| *b != [0u8; 32]),
        payload1 in any::<[u8; 32]>(),
        payload2 in any::<[u8; 32]>(),
        max_age in 1u64..10_000,
        max_skew in 0u64..1_000,
        now in 2_000u64..100_000,
    ) {
        prop_assume!(id1 != id2);
        prop_assume!(payload1 != payload2);

        let window = FreshnessWindow {
            max_age,
            max_future_skew: max_skew,
        };
        let mut guard = ReplayGuard::new(window, 1);

        // Null event ID is always malformed.
        let null_evt = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest: payload1,
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(null_evt, now),
            Err(ReplayError::MalformedEnvelope { event_id: [0u8; 32] })
        );

        // Future beyond max_future_skew is NotYetValid.
        let future_evt = PresentedEvent {
            event_id: id1,
            payload_digest: payload1,
            issued_at: now + max_skew + 1,
        };
        prop_assert!(matches!(
            guard.admit(future_evt, now),
            Err(ReplayError::NotYetValid { .. })
        ), "expected NotYetValid");

        // Fresh admission succeeds and populates ledger.
        let evt1 = PresentedEvent {
            event_id: id1,
            payload_digest: payload1,
            issued_at: now,
        };
        let accepted = guard.admit(evt1, now).expect("first fresh admission succeeds");
        prop_assert_eq!(accepted.fresh_until, now.saturating_add(max_age));
        prop_assert_eq!(guard.ledger_len(), 1);

        // Clock regression fails closed before any mutation.
        prop_assert_eq!(
            guard.admit(evt1, now - 1),
            Err(ReplayError::ClockRegressed {
                highest_now: now,
                now: now - 1,
            })
        );

        // Identical re-presentation is Replay; changed binding is BindingConflict.
        prop_assert_eq!(
            guard.admit(evt1, now),
            Err(ReplayError::Replay {
                event_id: id1,
                first_seen_at: now,
            })
        );
        let conflict = PresentedEvent {
            event_id: id1,
            payload_digest: payload2,
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(conflict, now),
            Err(ReplayError::BindingConflict {
                event_id: id1,
                first_seen_at: now,
            })
        );

        // Ledger at capacity=1 refuses a second live event.
        let evt2 = PresentedEvent {
            event_id: id2,
            payload_digest: payload2,
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(evt2, now),
            Err(ReplayError::LedgerSaturated { capacity: 1 })
        );

        // Advancing past evt1's freshness window prunes evt1, rejects evt1 as Expired,
        // and allows a fresh evt2_later to be admitted.
        let later = now + max_age + 1;
        prop_assert!(matches!(
            guard.admit(evt1, later),
            Err(ReplayError::Expired { .. })
        ), "expected Expired");
        prop_assert_eq!(guard.ledger_len(), 0);
        let evt2_later = PresentedEvent {
            event_id: id2,
            payload_digest: payload2,
            issued_at: later,
        };
        prop_assert!(guard.admit(evt2_later, later).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);
    }

    #[test]
    fn b04_signature_suite_registry_and_domain_preimage_invariants(
        suite_id in any::<u16>(),
        body_a in proptest::collection::vec(any::<u8>(), 0..128),
        body_b in proptest::collection::vec(any::<u8>(), 0..128),
    ) {
        let reg = SuiteRegistry::v1();
        let is_v1 = suite_id == SUITE_ED25519_DET_CBOR_V1;
        prop_assert_eq!(known_suite(suite_id).is_some(), is_v1);
        prop_assert_eq!(reg.allows(suite_id), is_v1);

        let empty_reg = SuiteRegistry::with_allowlist(&[]);
        prop_assert!(!empty_reg.allows(suite_id));

        let pre_a = signing_preimage(&body_a);
        let pre_b = signing_preimage(&body_b);
        prop_assert!(pre_a.starts_with(SIGNATURE_DOMAIN_PREFIX));
        prop_assert_eq!(pre_a[SIGNATURE_DOMAIN_PREFIX.len()], 0u8);
        prop_assert_eq!(&pre_a[SIGNATURE_DOMAIN_PREFIX.len() + 1..], body_a.as_slice());
        prop_assert_eq!(pre_a == pre_b, body_a == body_b);
    }

    #[test]
    fn b15_peer_priority_planning_and_search_deduplication(
        req_bytes in any::<[u8; 32]>(),
        prio_a in 0u32..100,
        prio_b in 0u32..100,
        res_id in any::<[u8; 32]>(),
        now in 100u64..10_000,
    ) {
        let mut policies = BTreeMap::new();
        policies.insert("peer-a".to_owned(), make_policy("peer-a", PeerClass::FullyTrusted, Some(50), Some(20_000)));
        policies.insert("peer-b".to_owned(), make_policy("peer-b", PeerClass::AcceptSignedFrom, Some(50), Some(20_000)));
        policies.insert("peer-send".to_owned(), make_policy("peer-send", PeerClass::SendOnly, Some(50), Some(20_000)));
        policies.insert("peer-expired".to_owned(), make_policy("peer-expired", PeerClass::FullyTrusted, Some(1), Some(50)));
        policies.insert("peer-disabled".to_owned(), make_policy("peer-disabled", PeerClass::FullyTrusted, Some(50), Some(20_000)));

        let mut disabled = BTreeSet::new();
        disabled.insert("peer-disabled".to_owned());

        let remotes = vec![
            RemoteEntry { peer_id: "peer-a".to_owned(), priority: prio_a },
            RemoteEntry { peer_id: "peer-b".to_owned(), priority: prio_b },
            RemoteEntry { peer_id: "peer-a".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "peer-missing".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "peer-send".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "peer-expired".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "peer-disabled".to_owned(), priority: 0 },
        ];

        let mut advice = RoutingAdvice::default();
        advice.down.insert("peer-a".to_owned());

        let p = plan(RequestId(req_bytes), &remotes, &policies, &disabled, Some(&advice), now);
        // Because peer-a is marked down in RoutingAdvice, up peer-b always precedes peer-a.
        prop_assert_eq!(p.order.as_slice(), &["peer-b".to_owned(), "peer-a".to_owned()]);
        prop_assert_eq!(
            p.skipped.clone(),
            vec![
                ("peer-a".to_owned(), SkipReason::DuplicateEntry),
                ("peer-missing".to_owned(), SkipReason::NoPolicy),
                ("peer-send".to_owned(), SkipReason::ClassForbidsQuery),
                ("peer-expired".to_owned(), SkipReason::PolicyNotInForce),
                ("peer-disabled".to_owned(), SkipReason::Disabled),
            ]
        );

        // Search enforces local-first, single-local, and deduplicated limit stopping.
        let mut search = Search::new(p, 1, true, now + 100);
        prop_assert_eq!(search.next(now), Err(SearchError::LocalNotFirst));
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));
        prop_assert_eq!(search.record_local(Answer::NotFound), Err(SearchError::LocalAlreadyAnswered));

        prop_assert_eq!(search.next(now), Ok(Next::Ask("peer-b".to_owned())));
        prop_assert_eq!(search.record_remote("peer-a", Answer::NotFound), Err(SearchError::NotAsked));

        let mut found = BTreeSet::new();
        found.insert(res_id);
        prop_assert_eq!(search.record_remote("peer-b", Answer::Found(found)), Ok(()));
        prop_assert_eq!(search.next(now + 1), Ok(Next::Stop(StopReason::LimitReached)));

        let out = search.outcome();
        prop_assert!(out.local_not_found);
        prop_assert_eq!(out.results.len(), 1);
        prop_assert_eq!(out.not_asked, vec!["peer-a".to_owned()]);
    }
}
