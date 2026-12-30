//! Cross-module property-based tests for `dht`, `hosted_graph_sync`, and `registry_signals`
//! (Run 18 audit slice: `dht+hosted_graph_sync+registry_signals`).

use std::collections::BTreeSet;

use id_core::custody::CustodyState;
use id_sync::dht::DhtPolicy;
use id_sync::hosted_graph_sync::{CustodyRecord, HostedGraphSyncCoordinator, TrackedItemKind};
use id_sync::registry_signals::{Continuity, ContinuityLink};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn dht_policy_from_worlds_deduplicates_sorts_and_toggles_is_on(
        worlds in proptest::collection::vec("[a-z0-9_-]{1,16}", 0..=16),
    ) {
        let policy = DhtPolicy::from_worlds(worlds.iter().cloned());
        let expected: BTreeSet<String> = worlds.into_iter().collect();

        if expected.is_empty() {
            prop_assert_eq!(&policy, &DhtPolicy::Off);
            prop_assert!(!policy.is_on());
            prop_assert_eq!(policy.opted_in().count(), 0);
        } else {
            prop_assert!(policy.is_on());
            let observed: Vec<String> = policy.opted_in().map(str::to_owned).collect();
            let expected_vec: Vec<String> = expected.into_iter().collect();
            prop_assert_eq!(observed, expected_vec);
        }
    }

    #[test]
    fn hosted_graph_sync_custody_rank_is_monotonic_and_json_roundtrips(
        item_id in "[0-9a-f]{16,64}",
        event_bytes in proptest::collection::vec(any::<u8>(), 1..=64),
        peer_id in "[a-z0-9_-]{4,24}",
        t0 in 1_000_u64..=10_000_000_u64,
        dt1 in 1_u64..=10_000_u64,
        dt2 in 1_u64..=10_000_u64,
        frontier_seq in 1_u64..=1_000_000_u64,
    ) {
        let mut coord = HostedGraphSyncCoordinator::new("bind-1", "https://hosted.example");
        let saved = coord.record_local_commit(item_id.clone(), event_bytes.clone(), t0);
        prop_assert_eq!(saved.state, CustodyState::Saved);
        prop_assert_eq!(saved.wire_state(), "saved");
        prop_assert_eq!(saved.kind, TrackedItemKind::GraphEvent);
        prop_assert_eq!(coord.pending_count(), 1);

        let t1 = t0.saturating_add(dt1);
        let Some(pending) = coord.queue_for_sync(&item_id, t1) else {
            return Err(TestCaseError::fail("queue_for_sync returned None for saved item"));
        };
        prop_assert_eq!(pending.state, CustodyState::Pending);
        prop_assert_eq!(pending.wire_state(), "pending");

        // Re-recording local commit must never downgrade Pending back to Saved.
        let idempotent = coord.record_local_commit(item_id.clone(), event_bytes, t1.saturating_add(1));
        prop_assert_eq!(idempotent.state, CustodyState::Pending);

        let t2 = t1.saturating_add(dt2);
        let Some(accepted) = coord.record_p2p_frontier_ack(&item_id, peer_id, frontier_seq, t2) else {
            return Err(TestCaseError::fail("record_p2p_frontier_ack returned None"));
        };
        prop_assert_eq!(accepted.state, CustodyState::Accepted);
        prop_assert_eq!(accepted.wire_state(), "accepted");

        // CustodyRecord JSON wire serialization round-trip.
        let json = serde_json::to_string(&accepted)
            .map_err(|err| TestCaseError::fail(format!("CustodyRecord serialize failed: {err}")))?;
        let decoded: CustodyRecord = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("CustodyRecord deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, accepted);
    }

    #[test]
    fn registry_signals_continuity_span_and_latest_invariants(
        timestamps in proptest::collection::vec(0_u64..=10_000_000_000_u64, 0..=16),
    ) {
        let links: Vec<ContinuityLink> = timestamps
            .iter()
            .enumerate()
            .map(|(idx, &ts)| ContinuityLink {
                seq: idx as u64,
                issued_at: ts,
                expires_at: ts.saturating_add(3600),
            })
            .collect();
        let cont = Continuity {
            links: links.clone(),
            regressions: Vec::new(),
            conflicting_seqs: Vec::new(),
        };

        prop_assert_eq!(cont.latest(), links.last());
        if timestamps.len() < 2 {
            prop_assert_eq!(cont.span_seconds(), 0);
        } else {
            let min_ts = timestamps.iter().copied().min().unwrap_or(0);
            let max_ts = timestamps.iter().copied().max().unwrap_or(0);
            prop_assert_eq!(cont.span_seconds(), max_ts - min_ts);
        }
    }
}

#[test]
fn dht_server_policy_toggle_invariants() {
    assert!(!DhtPolicy::from_server(false).is_on());
    assert!(DhtPolicy::from_server(true).is_on());
    assert_eq!(DhtPolicy::from_server(true).opted_in().count(), 0);
}
