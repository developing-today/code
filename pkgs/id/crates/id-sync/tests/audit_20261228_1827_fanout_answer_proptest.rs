//! Property-based audit suite for `id_sync::fanout_answer` (Run 1827).
//!
//! Covers `HopStatus` tri-partition invariants, v1 local-only serialization compatibility,
//! `FanoutCollector` planning and error paths (`DuplicatePeer`, `UnknownPeer`,
//! `AlreadyRecorded`, `StatusNeedsResponse`), deadline timeout enforcement, policy-exclusion
//! completeness rules, `finish_at_limit()` semantics, and `FanoutAnswer` JSON round-trips.

use id_sync::fanout_answer::{Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus};
use proptest::prelude::*;
use serde_json::Value;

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

fn arb_non_answer_status() -> impl Strategy<Value = HopStatus> {
    prop_oneof![
        Just(HopStatus::NotPermitted),
        Just(HopStatus::Ineligible),
        Just(HopStatus::Timeout),
        Just(HopStatus::Unavailable),
        Just(HopStatus::Refused),
        Just(HopStatus::BudgetExhausted),
        Just(HopStatus::ResultEvicted),
    ]
}

proptest! {
    #[test]
    fn hop_status_tri_partition_and_json_roundtrip(status in arb_hop_status()) {
        let flags = [
            status.is_answer(),
            status.is_policy_exclusion(),
            status.leaves_partial(),
        ];
        let true_count = flags.iter().filter(|&&b| b).count();
        prop_assert_eq!(true_count, 1);

        let Ok(json) = serde_json::to_string(&status) else {
            return Err(TestCaseError::fail("HopStatus must serialize"));
        };
        let Ok(decoded) = serde_json::from_str::<HopStatus>(&json) else {
            return Err(TestCaseError::fail("HopStatus must deserialize"));
        };
        prop_assert_eq!(decoded, status);
    }

    #[test]
    fn local_only_fanout_omits_v2_fields_on_wire(
        local in prop::collection::vec(any::<u32>(), 0..16),
        local_at in any::<u64>(),
        deadline in any::<u64>(),
    ) {
        let collector = FanoutCollector::new("local-peer".to_owned(), local.clone(), local_at, deadline);
        prop_assert_eq!(collector.deadline(), deadline);
        prop_assert_eq!(collector.planned_count(), 0);
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), 0);

        let answer = collector.finish();
        prop_assert!(answer.is_local_only());
        prop_assert!(!answer.is_complete());
        prop_assert!(!answer.is_partial());
        prop_assert_eq!(answer.unanswered_count(), 0);
        prop_assert_eq!(&answer.results, &local);

        let Ok(val) = serde_json::to_value(&answer) else {
            return Err(TestCaseError::fail("FanoutAnswer must serialize to JSON Value"));
        };
        let Some(obj) = val.as_object() else {
            return Err(TestCaseError::fail("FanoutAnswer must serialize as JSON object"));
        };
        prop_assert!(obj.contains_key("results"));
        prop_assert!(!obj.contains_key("completeness"));
        prop_assert!(!obj.contains_key("provenance"));
        prop_assert!(!obj.contains_key("unanswered_peers"));
    }

    #[test]
    fn collector_deadline_and_completeness_invariants(
        local in prop::collection::vec(0_u32..1000_u32, 0..4),
        deadline in 100_u64..10_000_u64,
        peer_outcomes in prop::collection::vec(
            (
                prop::option::of(prop::collection::vec(0_u32..1000_u32, 0..3)),
                arb_non_answer_status(),
                0_u64..20_000_u64,
                any::<bool>(),
            ),
            1..10,
        ),
    ) {
        let mut collector = FanoutCollector::new("local".to_owned(), local.clone(), 0, deadline);
        let total = peer_outcomes.len();

        for idx in 0..total {
            let pid = format!("peer-{idx}");
            prop_assert_eq!(collector.plan(&pid, vec!["local".to_owned(), pid.clone()]), Ok(()));
            // Duplicate peer planning is refused.
            prop_assert_eq!(
                collector.plan(&pid, Vec::new()),
                Err(FanoutError::DuplicatePeer(pid))
            );
        }
        prop_assert_eq!(collector.planned_count(), total);
        prop_assert_eq!(collector.pending_count(), total);

        let mut expected_unanswered = Vec::new();
        let mut expected_results = local;

        for (idx, (maybe_res, status, at, record_it)) in peer_outcomes.into_iter().enumerate() {
            let pid = format!("peer-{idx}");
            if !record_it {
                // Unrecorded planned peer times out on finish().
                expected_unanswered.push(pid);
                continue;
            }
            if let Some(res) = maybe_res {
                prop_assert_eq!(
                    collector.record_answer(&pid, res.clone(), format!("sig-{idx}"), None, at),
                    Ok(())
                );
                if at >= deadline {
                    expected_unanswered.push(pid.clone());
                } else {
                    expected_results.extend(res);
                }
            } else {
                prop_assert_eq!(collector.record_status(&pid, status, at), Ok(()));
                if status.leaves_partial() {
                    expected_unanswered.push(pid.clone());
                }
            }
            // Recording twice fails closed.
            prop_assert_eq!(
                collector.record_status(&pid, HopStatus::Timeout, at),
                Err(FanoutError::AlreadyRecorded(pid))
            );
            prop_assert_eq!(
                collector.recorded_count() + collector.pending_count(),
                collector.planned_count()
            );
        }

        let answer = collector.finish();
        prop_assert!(!answer.is_local_only());
        prop_assert_eq!(&answer.results, &expected_results);
        prop_assert_eq!(&answer.unanswered_peers, &expected_unanswered);
        prop_assert_eq!(answer.unanswered_count(), expected_unanswered.len());
        prop_assert_eq!(answer.provenance.len(), total + 1);
        prop_assert_eq!(answer.provenance[0].hop_index, 0);

        if expected_unanswered.is_empty() {
            prop_assert!(answer.is_complete());
            prop_assert_eq!(answer.completeness, Some(Completeness::Complete));
        } else {
            prop_assert!(answer.is_partial());
            prop_assert_eq!(answer.completeness, Some(Completeness::Partial));
        }

        // JSON round-trip preserves exact structure.
        let Ok(json) = serde_json::to_vec(&answer) else {
            return Err(TestCaseError::fail("FanoutAnswer must serialize"));
        };
        let Ok(decoded) = serde_json::from_slice::<FanoutAnswer<u32>>(&json) else {
            return Err(TestCaseError::fail("FanoutAnswer must deserialize"));
        };
        prop_assert_eq!(decoded, answer);
    }
}

#[test]
fn fanout_collector_error_paths_and_finish_at_limit() {
    let mut collector = FanoutCollector::<u32>::new("local".to_owned(), vec![1], 10, 100);
    assert_eq!(
        collector.record_status("ghost", HopStatus::Timeout, 50),
        Err(FanoutError::UnknownPeer("ghost".to_owned()))
    );

    assert_eq!(collector.plan("p1", vec!["p1".to_owned()]), Ok(()));
    assert_eq!(collector.plan("p2", vec!["p2".to_owned()]), Ok(()));
    assert_eq!(collector.plan("p3", vec!["p3".to_owned()]), Ok(()));

    assert_eq!(
        collector.record_status("p1", HopStatus::Answered, 20),
        Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
    );
    assert_eq!(
        collector.record_status("p1", HopStatus::Empty, 20),
        Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
    );

    // Policy exclusion on p1, answer on p2, leave p3 unasked -> finish_at_limit is Complete.
    assert_eq!(
        collector.record_status("p1", HopStatus::Ineligible, 20),
        Ok(())
    );
    assert_eq!(
        collector.record_answer("p2", vec![2], "sig-p2".to_owned(), None, 30),
        Ok(())
    );
    let answer = collector.finish_at_limit();
    assert!(answer.is_complete());
    assert_eq!(answer.unanswered_count(), 0);
    assert_eq!(answer.results, vec![1, 2]);
    // Local + p1 + p2 (p3 omitted because stop_at_limit never asked it).
    assert_eq!(answer.provenance.len(), 3);

    // Unknown JSON fields are rejected.
    let bad: Result<FanoutAnswer<u32>, _> =
        serde_json::from_str(r#"{"results":[],"extra_field":true}"#);
    assert!(bad.is_err());

    let bad_val: Result<Value, _> = serde_json::from_str(r#"{"results":[]}"#);
    assert!(bad_val.is_ok());
}
