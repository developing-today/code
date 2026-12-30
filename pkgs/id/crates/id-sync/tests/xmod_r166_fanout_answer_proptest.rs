//! Property-based tests for `id_sync::fanout_answer` (Refs #11414).
//!
//! Covers `HopStatus` 3-way classification, local-only v1 JSON compatibility,
//! `FanoutCollector` planning/recording error paths and counter invariants,
//! deadline cutoff (`at >= deadline` -> `Timeout`), policy-exclusion
//! completeness, `finish` vs. `finish_at_limit`, hop-order result/provenance
//! preservation, and `FanoutAnswer` serde roundtrip / `deny_unknown_fields`.

use id_sync::fanout_answer::{
    Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus,
};
use proptest::prelude::*;

fn arb_peer() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,12}"
}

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
    fn prop_hop_status_predicates_partition_all_variants(status in arb_hop_status()) {
        let flags = [
            status.is_answer(),
            status.is_policy_exclusion(),
            status.leaves_partial(),
        ];
        let true_count = flags.iter().filter(|&&b| b).count();
        prop_assert_eq!(true_count, 1);

        let Ok(json) = serde_json::to_string(&status) else {
            prop_assert!(false, "HopStatus failed to serialize");
            return Ok(());
        };
        let Ok(round) = serde_json::from_str::<HopStatus>(&json) else {
            prop_assert!(false, "HopStatus failed to deserialize");
            return Ok(());
        };
        prop_assert_eq!(round, status);
    }

    #[test]
    fn prop_local_only_answer_omits_fanout_fields_in_json(
        local_peer in arb_peer(),
        local_results in prop::collection::vec(any::<u32>(), 0..12),
        local_at in any::<u64>(),
        deadline in any::<u64>(),
        at_limit in any::<bool>(),
    ) {
        let collector = FanoutCollector::new(local_peer, local_results.clone(), local_at, deadline);
        prop_assert_eq!(collector.deadline(), deadline);
        prop_assert_eq!(collector.planned_count(), 0);
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), 0);

        let answer = if at_limit {
            collector.finish_at_limit()
        } else {
            collector.finish()
        };
        prop_assert!(answer.is_local_only());
        prop_assert!(!answer.is_complete());
        prop_assert!(!answer.is_partial());
        prop_assert_eq!(answer.unanswered_count(), 0);
        prop_assert_eq!(&answer.results, &local_results);

        let Ok(val) = serde_json::to_value(&answer) else {
            prop_assert!(false, "local FanoutAnswer failed to serialize");
            return Ok(());
        };
        let Some(obj) = val.as_object() else {
            prop_assert!(false, "expected JSON object");
            return Ok(());
        };
        prop_assert_eq!(obj.len(), 1);
        prop_assert!(obj.contains_key("results"));
    }

    #[test]
    fn prop_collector_error_paths_and_counters(
        local_peer in arb_peer(),
        p1 in arb_peer(),
        unknown in arb_peer(),
        status in arb_non_answer_status(),
    ) {
        prop_assume!(p1 != unknown);
        let mut collector = FanoutCollector::<u32>::new(local_peer, Vec::new(), 10, 1_000);

        prop_assert_eq!(collector.plan(&p1, vec![p1.clone()]), Ok(()));
        prop_assert_eq!(
            collector.plan(&p1, vec![p1.clone()]),
            Err(FanoutError::DuplicatePeer(p1.clone()))
        );
        prop_assert_eq!(collector.planned_count(), 1);
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), 1);

        prop_assert_eq!(
            collector.record_status(&p1, HopStatus::Answered, 20),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            collector.record_status(&p1, HopStatus::Empty, 20),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        );
        prop_assert_eq!(
            collector.record_status(&unknown, status, 20),
            Err(FanoutError::UnknownPeer(unknown.clone()))
        );
        prop_assert_eq!(
            collector.record_answer(&unknown, vec![1], String::from("sig"), None, 20),
            Err(FanoutError::UnknownPeer(unknown))
        );

        prop_assert_eq!(collector.record_status(&p1, status, 25), Ok(()));
        prop_assert_eq!(collector.recorded_count(), 1);
        prop_assert_eq!(collector.pending_count(), 0);
        prop_assert_eq!(
            collector.record_status(&p1, status, 30),
            Err(FanoutError::AlreadyRecorded(p1))
        );
    }

    #[test]
    fn prop_deadline_cutoff_converts_late_answer_to_timeout(
        results in prop::collection::vec(any::<u32>(), 0..8),
        deadline in 100u64..100_000u64,
        over_by in 0u64..1_000u64,
    ) {
        let mut late_c = FanoutCollector::new(String::from("me"), Vec::new(), 10, deadline);
        prop_assert!(late_c.plan("p1", vec![String::from("p1")]).is_ok());
        prop_assert!(
            late_c
                .record_answer(
                    "p1",
                    results.clone(),
                    String::from("sig"),
                    Some(String::from("rcpt")),
                    deadline + over_by,
                )
                .is_ok()
        );
        let late_ans = late_c.finish();
        prop_assert!(late_ans.is_partial());
        prop_assert!(late_ans.results.is_empty());
        prop_assert_eq!(late_ans.unanswered_peers, vec![String::from("p1")]);
        prop_assert_eq!(late_ans.provenance[1].status, HopStatus::Timeout);
        prop_assert_eq!(late_ans.provenance[1].generated_at, deadline);
        prop_assert_eq!(&late_ans.provenance[1].responder_signature, &None);
        prop_assert_eq!(&late_ans.provenance[1].receipt_digest, &None);

        // One ms before deadline is kept.
        let mut ontime_c = FanoutCollector::new(String::from("me"), Vec::new(), 10, deadline);
        prop_assert!(ontime_c.plan("p1", vec![String::from("p1")]).is_ok());
        prop_assert!(
            ontime_c
                .record_answer(
                    "p1",
                    results.clone(),
                    String::from("sig"),
                    None,
                    deadline - 1,
                )
                .is_ok()
        );
        let ontime_ans = ontime_c.finish();
        prop_assert!(ontime_ans.is_complete());
        prop_assert_eq!(&ontime_ans.results, &results);
        let expected_status = if results.is_empty() {
            HopStatus::Empty
        } else {
            HopStatus::Answered
        };
        prop_assert_eq!(ontime_ans.provenance[1].status, expected_status);
    }

    #[test]
    fn prop_policy_exclusions_preserve_complete_claim(
        excl_a in prop_oneof![Just(HopStatus::Ineligible), Just(HopStatus::NotPermitted)],
        excl_b in prop_oneof![Just(HopStatus::Ineligible), Just(HopStatus::NotPermitted)],
        local_vals in prop::collection::vec(any::<u32>(), 0..5),
    ) {
        let mut c = FanoutCollector::new(String::from("me"), local_vals.clone(), 5, 1_000);
        prop_assert!(c.plan("p1", vec![String::from("p1")]).is_ok());
        prop_assert!(c.plan("p2", vec![String::from("p2")]).is_ok());
        prop_assert!(c.record_status("p1", excl_a, 10).is_ok());
        prop_assert!(c.record_status("p2", excl_b, 20).is_ok());

        let ans = c.finish();
        prop_assert_eq!(ans.completeness, Some(Completeness::Complete));
        prop_assert!(ans.is_complete());
        prop_assert!(!ans.is_partial());
        prop_assert_eq!(ans.unanswered_count(), 0);
        prop_assert_eq!(ans.provenance.len(), 3);
        prop_assert_eq!(ans.results, local_vals);
    }

    #[test]
    fn prop_finish_vs_finish_at_limit_on_unrecorded_remotes(
        r1 in prop::collection::vec(any::<u32>(), 1..5),
        deadline in 500u64..10_000u64,
    ) {
        let mut c_full = FanoutCollector::new(String::from("me"), Vec::new(), 1, deadline);
        prop_assert!(c_full.plan("p1", vec![String::from("p1")]).is_ok());
        prop_assert!(c_full.plan("p2", vec![String::from("p2")]).is_ok());
        prop_assert!(
            c_full
                .record_answer("p1", r1.clone(), String::from("s1"), None, 10)
                .is_ok()
        );
        let ans_full = c_full.finish();
        prop_assert!(ans_full.is_partial());
        prop_assert_eq!(ans_full.provenance.len(), 3);
        prop_assert_eq!(ans_full.unanswered_peers, vec![String::from("p2")]);

        let mut c_lim = FanoutCollector::new(String::from("me"), Vec::new(), 1, deadline);
        prop_assert!(c_lim.plan("p1", vec![String::from("p1")]).is_ok());
        prop_assert!(c_lim.plan("p2", vec![String::from("p2")]).is_ok());
        prop_assert!(
            c_lim
                .record_answer("p1", r1, String::from("s1"), None, 10)
                .is_ok()
        );
        let ans_lim = c_lim.finish_at_limit();
        prop_assert!(ans_lim.is_complete());
        prop_assert_eq!(ans_lim.provenance.len(), 2);
        prop_assert!(ans_lim.unanswered_peers.is_empty());
    }

    #[test]
    fn prop_results_and_hop_indices_follow_planned_order(
        local_vals in prop::collection::vec(any::<u32>(), 0..4),
        p1_vals in prop::collection::vec(any::<u32>(), 0..4),
        p2_vals in prop::collection::vec(any::<u32>(), 0..4),
    ) {
        let mut c = FanoutCollector::new(String::from("me"), local_vals.clone(), 1, 5_000);
        prop_assert!(c.plan("first", vec![String::from("first")]).is_ok());
        prop_assert!(c.plan("second", vec![String::from("second")]).is_ok());

        // Record second before first to verify planned order wins over arrival order.
        prop_assert!(
            c.record_answer("second", p2_vals.clone(), String::from("s2"), None, 50)
                .is_ok()
        );
        prop_assert!(
            c.record_answer("first", p1_vals.clone(), String::from("s1"), None, 100)
                .is_ok()
        );

        let ans = c.finish();
        let mut expected = local_vals;
        expected.extend(p1_vals);
        expected.extend(p2_vals);
        prop_assert_eq!(ans.results, expected);
        prop_assert_eq!(ans.provenance[0].hop_index, 0);
        prop_assert_eq!(ans.provenance[1].hop_index, 1);
        prop_assert_eq!(&ans.provenance[1].peer_id, "first");
        prop_assert_eq!(ans.provenance[2].hop_index, 2);
        prop_assert_eq!(&ans.provenance[2].peer_id, "second");
    }

    #[test]
    fn prop_fanout_answer_serde_roundtrip_and_deny_unknown_fields(
        local_vals in prop::collection::vec(any::<u32>(), 0..5),
        remote_vals in prop::collection::vec(any::<u32>(), 0..5),
        status in arb_non_answer_status(),
    ) {
        let mut c = FanoutCollector::new(String::from("me"), local_vals, 1, 1_000);
        prop_assert!(c.plan("a", vec![String::from("a")]).is_ok());
        prop_assert!(c.plan("b", vec![String::from("b")]).is_ok());
        prop_assert!(
            c.record_answer("a", remote_vals, String::from("sig-a"), None, 50)
                .is_ok()
        );
        prop_assert!(c.record_status("b", status, 60).is_ok());
        let ans = c.finish();

        let Ok(encoded) = serde_json::to_string(&ans) else {
            prop_assert!(false, "FanoutAnswer failed to serialize");
            return Ok(());
        };
        let Ok(decoded) = serde_json::from_str::<FanoutAnswer<u32>>(&encoded) else {
            prop_assert!(false, "FanoutAnswer failed to deserialize");
            return Ok(());
        };
        prop_assert_eq!(&decoded, &ans);

        // Unknown top-level field must be rejected.
        let mut val = match serde_json::to_value(&decoded) {
            Ok(v) => v,
            Err(_) => {
                prop_assert!(false, "to_value failed");
                return Ok(());
            }
        };
        if let Some(map) = val.as_object_mut() {
            map.insert(String::from("unexpected_extra"), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<FanoutAnswer<u32>>(val).is_err());
    }

    #[test]
    fn prop_fanout_error_display_nonempty(peer in arb_peer()) {
        let errs = [
            FanoutError::UnknownPeer(peer.clone()),
            FanoutError::AlreadyRecorded(peer.clone()),
            FanoutError::DuplicatePeer(peer.clone()),
            FanoutError::StatusNeedsResponse(HopStatus::Answered),
        ];
        for err in &errs {
            let rendered = format!("{err}");
            prop_assert!(!rendered.is_empty());
        }
        let err0_rendered = format!("{}", errs[0]);
        let err1_rendered = format!("{}", errs[1]);
        let err2_rendered = format!("{}", errs[2]);
        prop_assert!(err0_rendered.contains(&peer));
        prop_assert!(err1_rendered.contains(&peer));
        prop_assert!(err2_rendered.contains(&peer));
    }
}
