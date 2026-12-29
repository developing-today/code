//! Property-based tests for `fanout_answer`.

use id_sync::fanout_answer::{
    Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus,
};
use proptest::prelude::*;

const ALL_STATUSES: [HopStatus; 9] = [
    HopStatus::Answered,
    HopStatus::Empty,
    HopStatus::NotPermitted,
    HopStatus::Ineligible,
    HopStatus::Timeout,
    HopStatus::Unavailable,
    HopStatus::Refused,
    HopStatus::BudgetExhausted,
    HopStatus::ResultEvicted,
];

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
    fn hop_status_partition_and_local_only_serde_contract(
        status_idx in 0usize..ALL_STATUSES.len(),
        local_items in prop::collection::vec(any::<u32>(), 0..16),
        local_at in any::<u64>(),
        deadline in any::<u64>(),
    ) {
        let status = ALL_STATUSES[status_idx];
        let flags = usize::from(status.is_answer())
            + usize::from(status.is_policy_exclusion())
            + usize::from(status.leaves_partial());
        prop_assert_eq!(flags, 1);

        let collector = FanoutCollector::new(
            String::from("local-node"),
            local_items.clone(),
            local_at,
            deadline,
        );
        prop_assert_eq!(collector.deadline(), deadline);
        prop_assert_eq!(collector.planned_count(), 0);
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), 0);

        let answer = collector.finish();
        prop_assert!(answer.is_local_only());
        prop_assert!(!answer.is_complete());
        prop_assert!(!answer.is_partial());
        prop_assert_eq!(answer.unanswered_count(), 0);
        prop_assert_eq!(&answer.results, &local_items);

        let json_res = serde_json::to_string(&answer);
        prop_assert!(json_res.is_ok());
        if let Ok(json) = json_res {
            prop_assert!(!json.contains("completeness"));
            prop_assert!(!json.contains("provenance"));
            prop_assert!(!json.contains("unanswered_peers"));
            let parsed: Result<FanoutAnswer<u32>, _> = serde_json::from_str(&json);
            prop_assert!(parsed.is_ok());
            if let Ok(roundtripped) = parsed {
                prop_assert_eq!(roundtripped, answer);
            }
        }
    }

    #[test]
    fn collector_deadline_cutoff_and_error_guardrails(
        deadline in 10u64..10_000u64,
        before_offset in 1u64..=10u64,
        after_offset in 0u64..500u64,
        remote_items in prop::collection::vec(any::<u32>(), 1..8),
        late_items in prop::collection::vec(any::<u32>(), 1..8),
    ) {
        let mut collector = FanoutCollector::new(
            String::from("local"),
            vec![1u32],
            0,
            deadline,
        );
        prop_assert_eq!(collector.plan("peer-on-time", vec![String::from("peer-on-time")]), Ok(()));
        prop_assert_eq!(
            collector.plan("peer-on-time", vec![String::from("peer-on-time")]),
            Err(FanoutError::DuplicatePeer(String::from("peer-on-time")))
        );
        prop_assert_eq!(collector.plan("peer-late", vec![String::from("peer-late")]), Ok(()));
        prop_assert_eq!(collector.planned_count(), 2);
        prop_assert_eq!(collector.pending_count(), 2);

        prop_assert_eq!(
            collector.record_status("peer-on-time", HopStatus::Answered, 1),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            collector.record_status("peer-on-time", HopStatus::Empty, 1),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        );
        prop_assert_eq!(
            collector.record_status("unknown-peer", HopStatus::Timeout, 1),
            Err(FanoutError::UnknownPeer(String::from("unknown-peer")))
        );

        let on_time_at = deadline.saturating_sub(before_offset);
        prop_assert_eq!(
            collector.record_answer(
                "peer-on-time",
                remote_items.clone(),
                String::from("sig-ok"),
                None,
                on_time_at,
            ),
            Ok(())
        );
        prop_assert_eq!(
            collector.record_status("peer-on-time", HopStatus::Timeout, deadline),
            Err(FanoutError::AlreadyRecorded(String::from("peer-on-time")))
        );

        let late_at = deadline.saturating_add(after_offset);
        prop_assert_eq!(
            collector.record_answer(
                "peer-late",
                late_items,
                String::from("sig-late"),
                Some(String::from("rcpt-late")),
                late_at,
            ),
            Ok(())
        );
        prop_assert_eq!(collector.recorded_count(), 2);
        prop_assert_eq!(collector.pending_count(), 0);

        let answer = collector.finish();
        prop_assert!(answer.is_partial());
        prop_assert_eq!(answer.unanswered_peers, vec![String::from("peer-late")]);
        prop_assert_eq!(answer.results.len(), 1 + remote_items.len());
        prop_assert_eq!(answer.provenance.len(), 3);
        prop_assert_eq!(answer.provenance[1].status, HopStatus::Answered);
        prop_assert_eq!(answer.provenance[2].status, HopStatus::Timeout);
        prop_assert_eq!(answer.provenance[2].generated_at, deadline);
        prop_assert!(answer.provenance[2].responder_signature.is_none());
    }

    #[test]
    fn finish_vs_finish_at_limit_completeness_and_provenance_conservation(
        outcomes in prop::collection::vec(
            prop_oneof![
                Just(None),
                arb_non_answer_status().prop_map(Some),
            ],
            1..12,
        ),
        use_at_limit in any::<bool>(),
    ) {
        let mut collector = FanoutCollector::<u32>::new(
            String::from("local"),
            Vec::new(),
            5,
            1_000,
        );
        let mut expected_recorded = 0usize;
        let mut expected_unanswered = Vec::new();

        for (idx, maybe_status) in outcomes.iter().enumerate() {
            let peer = format!("peer-{idx:02}");
            prop_assert_eq!(collector.plan(&peer, vec![peer.clone()]), Ok(()));
            if let Some(status) = maybe_status {
                prop_assert_eq!(collector.record_status(&peer, *status, 100), Ok(()));
                expected_recorded += 1;
                if status.leaves_partial() {
                    expected_unanswered.push(peer);
                }
            } else if !use_at_limit {
                expected_unanswered.push(peer);
            }
        }

        let planned = outcomes.len();
        prop_assert_eq!(collector.planned_count(), planned);
        prop_assert_eq!(collector.recorded_count(), expected_recorded);
        prop_assert_eq!(collector.pending_count(), planned - expected_recorded);

        let answer = if use_at_limit {
            collector.finish_at_limit()
        } else {
            collector.finish()
        };

        let expected_prov_len = if use_at_limit {
            expected_recorded + 1
        } else {
            planned + 1
        };
        prop_assert_eq!(answer.provenance.len(), expected_prov_len);
        prop_assert_eq!(&answer.unanswered_peers, &expected_unanswered);
        prop_assert_eq!(answer.unanswered_count(), expected_unanswered.len());

        let expected_completeness = if expected_unanswered.is_empty() {
            Completeness::Complete
        } else {
            Completeness::Partial
        };
        prop_assert_eq!(answer.completeness, Some(expected_completeness));
        prop_assert_eq!(answer.is_complete(), expected_unanswered.is_empty());
        prop_assert_eq!(answer.is_partial(), !expected_unanswered.is_empty());

        for (i, entry) in answer.provenance.iter().enumerate() {
            prop_assert_eq!(entry.hop_index as usize, i);
        }
    }
}
