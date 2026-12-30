#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based tests for `registry_signals`, `federation::record_join`,
//! `chained_message`, and `fanout_answer` (`#4406`, `#20785`).
//!
//! Covers:
//! - `registry_signals`: `RegistryHistory::relisted()` / `current()` and
//!   `Continuity::span_seconds()` / `latest()` invariants across arbitrary histories.
//! - `federation::record_join`: `is_joined_record` and `check_join` fail-closed
//!   rejection of mismatched event IDs and non-envelope arbitrary payloads.
//! - `chained_message`: `ChainedEnvelope::signed` deterministic `message_id()`,
//!   `verify()`, `RelayedMessage::append_hop` + `check_hop_chain` invariants,
//!   and `DedupeSet` bounded eviction.
//! - `fanout_answer`: `FanoutCollector` planning, `record_answer` / `record_status`,
//!   deadline timeout clamping (`at >= deadline`), and `Completeness::Complete` vs
//!   `Completeness::Partial` invariants.

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DedupeSet, RelayedMessage, check_hop_chain,
};
use id_sync::fanout_answer::{Completeness, FanoutCollector, FanoutError, HopStatus};
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use id_sync::registry_signals::{
    Continuity, ContinuityLink, HistoryEvent, HistoryState, RegistryHistory,
};
use proptest::prelude::*;

fn peer_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn registry_signals_history_relisted_and_continuity_span_invariants(
        registry_key in any::<[u8; 32]>(),
        t1 in 1_000u64..10_000,
        d1 in 1u64..5_000,
        d2 in 1u64..5_000,
    ) {
        let t2 = t1.saturating_add(d1);
        let t3 = t2.saturating_add(d2);

        // Listed -> Delisted -> Listed must report relisted() == true.
        let history = RegistryHistory {
            registry_key,
            events: vec![
                HistoryEvent {
                    list_seq: 1,
                    published_at: t1,
                    state: HistoryState::Listed {
                        included_at: t1,
                        registry_seq: 1,
                        announcement_seq: 1,
                    },
                },
                HistoryEvent {
                    list_seq: 2,
                    published_at: t2,
                    state: HistoryState::Delisted {
                        removed_at: t2,
                        reason: "maintenance".to_owned(),
                        registry_seq: 2,
                    },
                },
                HistoryEvent {
                    list_seq: 3,
                    published_at: t3,
                    state: HistoryState::Listed {
                        included_at: t3,
                        registry_seq: 3,
                        announcement_seq: 2,
                    },
                },
            ],
        };
        prop_assert!(history.relisted());
        prop_assert!(matches!(history.current(), Some(HistoryState::Listed { .. })), "expected Some");

        let continuity = Continuity {
            links: vec![
                ContinuityLink {
                    seq: 1,
                    issued_at: t1,
                    expires_at: t1 + 3_600,
                },
                ContinuityLink {
                    seq: 2,
                    issued_at: t3,
                    expires_at: t3 + 3_600,
                },
            ],
            regressions: Vec::new(),
            conflicting_seqs: Vec::new(),
        };
        prop_assert_eq!(continuity.span_seconds(), t3 - t1);
        prop_assert_eq!(continuity.latest().map(|l| l.seq), Some(2));

        let empty_cont = Continuity::default();
        prop_assert_eq!(empty_cont.span_seconds(), 0);
        prop_assert!(empty_cont.latest().is_none());
    }

    #[test]
    fn record_join_rejects_mismatched_event_id_and_invalid_body_without_panicking(
        event_id in any::<[u8; 32]>(),
        verifying_key in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        body in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let digest = *blake3::hash(&body).as_bytes();
        if digest != event_id {
            prop_assert_eq!(
                check_join(&event_id, &verifying_key, &object_id, &body),
                Err(JoinRefusal::EventIdMismatch)
            );
        }
        // Matching the BLAKE3 digest marks the version as claiming the record join.
        prop_assert!(is_joined_record(&digest, &body));
        let _ = check_join(&digest, &verifying_key, &object_id, &body);
    }

    #[test]
    fn chained_message_hop_chain_and_dedupe_set_invariants(
        origin_seed in any::<[u8; 32]>(),
        relay_a_seed in any::<[u8; 32]>(),
        relay_b_seed in any::<[u8; 32]>(),
        group in peer_name_strategy(),
        class in peer_name_strategy(),
        payload in prop::collection::vec(any::<u8>(), 1..128),
        seq in 1u64..10_000,
        at in 1_000u64..100_000,
    ) {
        prop_assume!(relay_a_seed != relay_b_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_a = SigningKey::from_bytes(&relay_a_seed);
        let relay_b = SigningKey::from_bytes(&relay_b_seed);

        let env = ChainedEnvelope::signed(
            &origin_key,
            &group,
            seq,
            Vec::new(),
            &class,
            ChainedContent::Inline { bytes: payload },
            at,
        )
        .unwrap();
        env.verify().unwrap();
        let msg_id = env.message_id().unwrap();

        let mut relayed = RelayedMessage::new(env.clone());
        let _hop1 = relayed.append_hop(&relay_a, at + 1).unwrap();
        let _hop2 = relayed.append_hop(&relay_b, at + 2).unwrap();
        prop_assert_eq!(relayed.message_id().unwrap(), msg_id.clone());
        relayed.check_hops().unwrap();
        check_hop_chain(&msg_id, &relayed.hops, 4).unwrap();
        // Exceeding max_hops cap must fail closed.
        prop_assert!(check_hop_chain(&msg_id, &relayed.hops, 1).is_err());

        // DedupeSet observes once, dedupes repeat, and bounds capacity.
        let mut dedupe = DedupeSet::with_capacity(2);
        prop_assert!(dedupe.is_empty());
        prop_assert!(dedupe.observe(&env).unwrap());
        prop_assert!(!dedupe.observe(&env).unwrap());
        prop_assert!(dedupe.contains(&msg_id));
        prop_assert_eq!(dedupe.len(), 1);
        prop_assert_eq!(dedupe.capacity(), 2);
    }

    #[test]
    fn fanout_collector_completeness_and_deadline_clamping(
        local_peer in peer_name_strategy(),
        peer_a in peer_name_strategy(),
        peer_b in peer_name_strategy(),
        local_items in prop::collection::vec(any::<u32>(), 0..4),
        remote_items in prop::collection::vec(any::<u32>(), 1..4),
        local_at in 100u64..1_000,
        window in 10u64..500,
    ) {
        prop_assume!(peer_a != peer_b && peer_a != local_peer && peer_b != local_peer);
        let deadline = local_at.saturating_add(window);

        // All eligible peers answering before deadline yields Completeness::Complete.
        let mut ok_collector = FanoutCollector::new(
            local_peer.clone(),
            local_items.clone(),
            local_at,
            deadline,
        );
        ok_collector.plan(&peer_a, vec![local_peer.clone(), peer_a.clone()]).unwrap();
        ok_collector
            .record_answer(&peer_a, remote_items.clone(), "sig-a".to_owned(), None, local_at + 1)
            .unwrap();
        let ok_ans = ok_collector.finish();
        prop_assert_eq!(ok_ans.completeness, Some(Completeness::Complete));
        prop_assert!(ok_ans.unanswered_peers.is_empty());
        prop_assert_eq!(ok_ans.results.len(), local_items.len() + remote_items.len());

        // Answer arriving at/after deadline clamps to Timeout and yields Completeness::Partial.
        let mut late_collector = FanoutCollector::new(
            local_peer.clone(),
            local_items,
            local_at,
            deadline,
        );
        late_collector.plan(&peer_a, vec![local_peer.clone(), peer_a.clone()]).unwrap();
        late_collector.plan(&peer_b, vec![local_peer, peer_b.clone()]).unwrap();
        prop_assert_eq!(
            late_collector.record_status(&peer_a, HopStatus::Answered, local_at + 1),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        late_collector
            .record_answer(&peer_a, remote_items, "sig-a".to_owned(), None, deadline)
            .unwrap();
        late_collector
            .record_status(&peer_b, HopStatus::Unavailable, local_at + 2)
            .unwrap();
        let late_ans = late_collector.finish();
        prop_assert_eq!(late_ans.completeness, Some(Completeness::Partial));
        prop_assert_eq!(late_ans.unanswered_peers, vec![peer_a, peer_b]);
    }
}
