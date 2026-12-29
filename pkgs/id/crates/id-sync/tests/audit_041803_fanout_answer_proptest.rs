#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_sync::fanout_answer` (Refs #11414).

use id_sync::fanout_answer::{
    Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus, ProvenanceEntry,
};
use proptest::prelude::*;

fn hop_status_strategy() -> impl Strategy<Value = HopStatus> {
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

fn non_answer_status_strategy() -> impl Strategy<Value = HopStatus> {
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
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn hop_status_classification_forms_exact_three_way_partition(
        status in hop_status_strategy(),
    ) {
        let a = status.is_answer();
        let p = status.is_policy_exclusion();
        let l = status.leaves_partial();

        // Exactly one of the three predicates must hold for every HopStatus variant.
        let count = usize::from(a) + usize::from(p) + usize::from(l);
        prop_assert_eq!(count, 1);

        // Serde snake_case round-trip.
        let encoded = serde_json::to_string(&status).unwrap();
        let decoded: HopStatus = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, status);
    }

    #[test]
    fn local_only_fanout_omits_wire_fields_and_round_trips(
        local in prop::collection::vec(any::<u32>(), 0..16),
        local_at in 0_u64..100_000,
        deadline in 0_u64..100_000,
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

        let val = serde_json::to_value(&answer).unwrap();
        let obj = val.as_object().unwrap();
        prop_assert!(obj.contains_key("results"));
        prop_assert!(!obj.contains_key("completeness"));
        prop_assert!(!obj.contains_key("provenance"));
        prop_assert!(!obj.contains_key("unanswered_peers"));

        let decoded: FanoutAnswer<u32> = serde_json::from_value(val).unwrap();
        prop_assert_eq!(decoded, answer);
    }

    #[test]
    fn policy_exclusions_never_make_complete_answer_partial(
        local in prop::collection::vec(any::<u32>(), 0..4),
        remote_outcomes in prop::collection::vec(
            prop_oneof![
                Just(0_u8), // Answered with 1 result
                Just(1_u8), // Empty answer
                Just(2_u8), // Ineligible
                Just(3_u8), // NotPermitted
            ],
            1..12,
        ),
        deadline in 1_000_u64..100_000,
    ) {
        let mut collector = FanoutCollector::new("local".to_owned(), local.clone(), 100, deadline);
        let mut expected_results = local;

        for (i, kind) in remote_outcomes.iter().copied().enumerate() {
            let peer = format!("peer-{i}");
            collector.plan(&peer, vec!["local".to_owned(), peer.clone()]).unwrap();
            match kind {
                0 => {
                    collector
                        .record_answer(&peer, vec![i as u32], format!("sig-{i}"), None, deadline - 1)
                        .unwrap();
                    expected_results.push(i as u32);
                }
                1 => {
                    collector
                        .record_answer(&peer, Vec::new(), format!("sig-{i}"), None, deadline - 1)
                        .unwrap();
                }
                2 => {
                    collector.record_status(&peer, HopStatus::Ineligible, deadline - 1).unwrap();
                }
                _ => {
                    collector.record_status(&peer, HopStatus::NotPermitted, deadline - 1).unwrap();
                }
            }
        }

        prop_assert_eq!(collector.planned_count(), remote_outcomes.len());
        prop_assert_eq!(collector.recorded_count(), remote_outcomes.len());
        prop_assert_eq!(collector.pending_count(), 0);

        let answer = collector.finish();
        prop_assert!(answer.is_complete());
        prop_assert_eq!(answer.completeness, Some(Completeness::Complete));
        prop_assert_eq!(answer.unanswered_count(), 0);
        prop_assert_eq!(answer.results, expected_results);
        prop_assert_eq!(answer.provenance.len(), remote_outcomes.len() + 1);
        for (idx, entry) in answer.provenance.iter().enumerate() {
            prop_assert_eq!(entry.hop_index, idx as u32);
        }
    }

    #[test]
    fn late_answers_and_unrecorded_peers_timeout_while_finish_at_limit_omits_unasked(
        n_remotes in 2_usize..10,
        deadline in 1_000_u64..50_000,
        extra in 0_u64..5_000,
    ) {
        // 1. Late answer (at >= deadline) turns into Timeout and makes answer Partial.
        let mut late_col: FanoutCollector<u32> =
            FanoutCollector::new("local".to_owned(), vec![99], 500, deadline);
        late_col.plan("p0", vec!["local".to_owned(), "p0".to_owned()]).unwrap();
        late_col.plan("p1", vec!["local".to_owned(), "p1".to_owned()]).unwrap();
        late_col
            .record_answer("p0", vec![1, 2], "sig-late".to_owned(), None, deadline.saturating_add(extra))
            .unwrap();
        // p1 left unrecorded.
        let late_ans = late_col.finish();
        prop_assert!(late_ans.is_partial());
        prop_assert_eq!(late_ans.results, vec![99]);
        prop_assert_eq!(late_ans.unanswered_peers, vec!["p0".to_owned(), "p1".to_owned()]);
        prop_assert_eq!(late_ans.provenance[1].status, HopStatus::Timeout);
        prop_assert_eq!(&late_ans.provenance[1].responder_signature, &None);
        prop_assert_eq!(late_ans.provenance[1].generated_at, deadline);
        prop_assert_eq!(late_ans.provenance[2].status, HopStatus::Timeout);

        // 2. finish_at_limit drops unrecorded trailing remotes and stays Complete.
        let mut lim_col: FanoutCollector<u32> =
            FanoutCollector::new("local".to_owned(), vec![10], 500, deadline);
        for i in 0..n_remotes {
            lim_col.plan(&format!("r{i}"), vec!["local".to_owned(), format!("r{i}")]).unwrap();
        }
        lim_col
            .record_answer("r0", vec![20], "sig-0".to_owned(), Some("rcpt-0".to_owned()), deadline - 1)
            .unwrap();
        let lim_ans = lim_col.finish_at_limit();
        prop_assert!(lim_ans.is_complete());
        prop_assert_eq!(&lim_ans.results, &vec![10, 20]);
        prop_assert_eq!(lim_ans.provenance.len(), 2);
        prop_assert_eq!(lim_ans.unanswered_count(), 0);
    }

    #[test]
    fn collector_error_paths_reject_duplicate_unknown_already_recorded_and_answer_status(
        status in non_answer_status_strategy(),
        deadline in 1_000_u64..10_000,
    ) {
        let mut col: FanoutCollector<u32> =
            FanoutCollector::new("local".to_owned(), Vec::new(), 100, deadline);
        col.plan("p1", vec!["local".to_owned(), "p1".to_owned()]).unwrap();
        prop_assert_eq!(
            col.plan("p1", Vec::new()),
            Err(FanoutError::DuplicatePeer("p1".to_owned()))
        );
        prop_assert_eq!(
            col.record_status("missing", status, 200),
            Err(FanoutError::UnknownPeer("missing".to_owned()))
        );
        prop_assert_eq!(
            col.record_status("p1", HopStatus::Answered, 200),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            col.record_status("p1", HopStatus::Empty, 200),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        );
        col.record_status("p1", status, 200).unwrap();
        prop_assert_eq!(
            col.record_status("p1", status, 201),
            Err(FanoutError::AlreadyRecorded("p1".to_owned()))
        );

        let bad_entry = r#"{"hop_index":0,"peer_id":"p","path":[],"status":"answered","generated_at":1,"extra":1}"#;
        prop_assert!(serde_json::from_str::<ProvenanceEntry>(bad_entry).is_err());
    }
}
