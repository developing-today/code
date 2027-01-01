//! Property-based tests for `id_sync::fanout_answer` (#4406, #25105).
//!
//! Covers `HopStatus` classification partition and serde round-trips, v1
//! local-only wire omission, `FanoutCollector` deadline enforcement, policy
//! exclusion vs. partial completeness invariants, `finish_at_limit`, and
//! `FanoutError` guard paths.
//!
//! # ABI.md Drift Audit (`2027-01-01T04:11:53Z`)
//!
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at base `bbb63250d731a4375bc39c60fab92102558665ee`.
//!
//! - **Surface**: Pure Rust `id-sync` property-based test suite for `fanout_answer` (`HopStatus`,
//!   `FanoutCollector`, `FanoutError`); defines no `extern "C"`, `#[no_mangle]`, `roc_fx_*`, or
//!   `roc_alloc` FFI symbols.
//! - **Drift Status**: Zero ABI drift detected; no Roc host/guest calling-convention boundary is
//!   crossed by this test module.

use id_sync::fanout_answer::{Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus};
use proptest::prelude::*;

fn arb_hop_status() -> impl Strategy<Value = HopStatus> {
    prop_oneof![
        Just(HopStatus::Answered),
        Just(HopStatus::Empty),
        Just(HopStatus::NotPermitted),
        Just(HopStatus::Ineligible),
        Just(HopStatus::Timeout),
        Just(HopStatus::Unavailable),
        Just(HopStatus::Refused),
        Just(HopStatus::BudgetExhausted),
        Just(HopStatus::ResultEvicted),
    ]
}

#[derive(Debug, Clone)]
enum PeerAction {
    OnTime(Vec<u32>),
    Late(Vec<u32>),
    Status(HopStatus),
    Unrecorded,
}

fn arb_peer_action() -> impl Strategy<Value = PeerAction> {
    prop_oneof![
        prop::collection::vec(any::<u32>(), 0..=3).prop_map(PeerAction::OnTime),
        prop::collection::vec(any::<u32>(), 0..=3).prop_map(PeerAction::Late),
        prop_oneof![
            Just(HopStatus::NotPermitted),
            Just(HopStatus::Ineligible),
            Just(HopStatus::Timeout),
            Just(HopStatus::Unavailable),
            Just(HopStatus::Refused),
            Just(HopStatus::BudgetExhausted),
            Just(HopStatus::ResultEvicted),
        ]
        .prop_map(PeerAction::Status),
        Just(PeerAction::Unrecorded),
    ]
}

proptest! {
    #[test]
    fn hop_status_partition_is_exhaustive_disjoint_and_serde_roundtrips(status in arb_hop_status()) {
        let flags = [
            status.is_answer(),
            status.is_policy_exclusion(),
            status.leaves_partial(),
        ];
        let true_count = flags.into_iter().filter(|&flag| flag).count();
        prop_assert_eq!(true_count, 1);

        let Ok(json) = serde_json::to_string(&status) else {
            return Err(TestCaseError::fail("HopStatus should serialize"));
        };
        let Ok(decoded) = serde_json::from_str::<HopStatus>(&json) else {
            return Err(TestCaseError::fail("HopStatus should deserialize"));
        };
        prop_assert_eq!(decoded, status);
    }

    #[test]
    fn local_only_answer_omits_fanout_fields_and_roundtrips_json(
        local_results in prop::collection::vec(any::<u32>(), 0..=8),
        local_at in any::<u64>(),
        deadline in any::<u64>(),
    ) {
        let collector = FanoutCollector::new("local".to_owned(), local_results.clone(), local_at, deadline);
        prop_assert_eq!(collector.deadline(), deadline);
        prop_assert_eq!(collector.planned_count(), 0);
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), 0);

        let answer = collector.finish();
        prop_assert!(answer.is_local_only());
        prop_assert!(!answer.is_complete());
        prop_assert!(!answer.is_partial());
        prop_assert_eq!(&answer.results, &local_results);
        prop_assert!(answer.provenance.is_empty());
        prop_assert!(answer.unanswered_peers.is_empty());

        let Ok(json) = serde_json::to_string(&answer) else {
            return Err(TestCaseError::fail("FanoutAnswer should serialize"));
        };
        prop_assert!(!json.contains("completeness"));
        prop_assert!(!json.contains("provenance"));
        prop_assert!(!json.contains("unanswered_peers"));

        let Ok(decoded) = serde_json::from_str::<FanoutAnswer<u32>>(&json) else {
            return Err(TestCaseError::fail("FanoutAnswer should deserialize"));
        };
        prop_assert_eq!(decoded, answer);
    }

    #[test]
    fn collector_finish_enforces_deadline_hop_order_and_completeness(
        local_results in prop::collection::vec(any::<u32>(), 0..=4),
        actions in prop::collection::vec(arb_peer_action(), 1..=10),
        deadline in 100_u64..=100_000,
    ) {
        let mut collector = FanoutCollector::new("local".to_owned(), local_results.clone(), 0, deadline);
        let mut expected_results = local_results;
        let mut expected_unanswered = Vec::new();
        let mut expected_recorded = 0_usize;

        for (idx, action) in actions.iter().enumerate() {
            let peer = format!("peer-{idx}");
            prop_assert_eq!(collector.plan(&peer, vec!["local".to_owned(), peer.clone()]), Ok(()));

            match action {
                PeerAction::OnTime(vals) => {
                    prop_assert_eq!(
                        collector.record_answer(&peer, vals.clone(), format!("sig-{idx}"), None, deadline - 1),
                        Ok(())
                    );
                    expected_results.extend(vals.iter().copied());
                    expected_recorded += 1;
                }
                PeerAction::Late(vals) => {
                    prop_assert_eq!(
                        collector.record_answer(&peer, vals.clone(), format!("sig-{idx}"), None, deadline),
                        Ok(())
                    );
                    expected_unanswered.push(peer);
                    expected_recorded += 1;
                }
                PeerAction::Status(status) => {
                    prop_assert_eq!(collector.record_status(&peer, *status, deadline - 1), Ok(()));
                    if status.leaves_partial() {
                        expected_unanswered.push(peer);
                    }
                    expected_recorded += 1;
                }
                PeerAction::Unrecorded => {
                    expected_unanswered.push(peer);
                }
            }
        }

        prop_assert_eq!(collector.planned_count(), actions.len());
        prop_assert_eq!(collector.recorded_count(), expected_recorded);
        prop_assert_eq!(collector.pending_count(), actions.len() - expected_recorded);

        let answer = collector.finish();
        prop_assert!(!answer.is_local_only());
        prop_assert_eq!(&answer.results, &expected_results);
        prop_assert_eq!(&answer.unanswered_peers, &expected_unanswered);
        prop_assert_eq!(answer.provenance.len(), actions.len() + 1);

        let expected_completeness = if expected_unanswered.is_empty() {
            Completeness::Complete
        } else {
            Completeness::Partial
        };
        prop_assert_eq!(answer.completeness, Some(expected_completeness));
        prop_assert_eq!(answer.is_complete(), expected_completeness == Completeness::Complete);
        prop_assert_eq!(answer.is_partial(), expected_completeness == Completeness::Partial);

        for (pos, entry) in answer.provenance.iter().enumerate() {
            let expected_hop = u32::try_from(pos).unwrap_or(u32::MAX);
            prop_assert_eq!(entry.hop_index, expected_hop);
        }
    }

    #[test]
    fn collector_finish_at_limit_and_error_guards(
        answered_vals in prop::collection::vec(any::<u32>(), 1..=4),
        unasked_count in 1_usize..=5,
        deadline in 100_u64..=10_000,
    ) {
        let mut collector = FanoutCollector::new("local".to_owned(), Vec::new(), 0, deadline);
        prop_assert_eq!(collector.plan("peer-0", vec!["local".to_owned(), "peer-0".to_owned()]), Ok(()));
        prop_assert_eq!(
            collector.plan("peer-0", vec!["local".to_owned(), "peer-0".to_owned()]),
            Err(FanoutError::DuplicatePeer("peer-0".to_owned()))
        );
        prop_assert_eq!(
            collector.record_status("missing-peer", HopStatus::Timeout, 10),
            Err(FanoutError::UnknownPeer("missing-peer".to_owned()))
        );
        prop_assert_eq!(
            collector.record_status("peer-0", HopStatus::Answered, 10),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            collector.record_status("peer-0", HopStatus::Empty, 10),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        );

        prop_assert_eq!(
            collector.record_answer("peer-0", answered_vals.clone(), "sig-0".to_owned(), None, deadline - 1),
            Ok(())
        );
        prop_assert_eq!(
            collector.record_status("peer-0", HopStatus::Timeout, deadline - 1),
            Err(FanoutError::AlreadyRecorded("peer-0".to_owned()))
        );

        for idx in 1..=unasked_count {
            let peer = format!("peer-{idx}");
            prop_assert_eq!(collector.plan(&peer, vec!["local".to_owned(), peer.clone()]), Ok(()));
        }

        let answer = collector.finish_at_limit();
        prop_assert!(answer.is_complete());
        prop_assert!(answer.unanswered_peers.is_empty());
        prop_assert_eq!(answer.provenance.len(), 2);
        prop_assert_eq!(answer.results, answered_vals);
    }
}
