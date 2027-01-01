//! Cross-module property-based tests for the `id-sync` federated fan-out answer
//! envelope, provenance completeness, and B16 child budget allocation pipeline
//! (`fanout_answer`, `federation::slices::b16_fanout_budget`, and
//! `federation::slices::b20_request_identity`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_sync::fanout_answer::{Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus};
use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, ChildAllocator, Dimension, Grant,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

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
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_fanout_collector_local_only_and_completeness_partition(
        local_vals in prop::collection::vec(any::<u64>(), 0..=8),
        remote_statuses in prop::collection::vec(arb_non_answer_status(), 0..=6),
        answered_count in 0usize..=4usize,
    ) {
        let deadline = 10_000u64;

        // Local-only fan-out (0 remotes) preserves v1 compatibility.
        let local_collector = FanoutCollector::new(
            "local-node".to_owned(),
            local_vals.clone(),
            1_000,
            deadline,
        );
        let local_ans = local_collector.finish();
        prop_assert!(local_ans.is_local_only());
        prop_assert!(!local_ans.is_complete());
        prop_assert!(!local_ans.is_partial());
        prop_assert!(local_ans.provenance.is_empty());
        prop_assert!(local_ans.unanswered_peers.is_empty());
        prop_assert_eq!(&local_ans.results, &local_vals);

        // JSON serialization omits fan-out fields for v1 local-only answers.
        let json_val = serde_json::to_value(&local_ans).expect("serialize local answer");
        let obj = json_val.as_object().expect("json object");
        prop_assert!(!obj.contains_key("completeness"));
        prop_assert!(!obj.contains_key("provenance"));
        prop_assert!(!obj.contains_key("unanswered_peers"));

        if remote_statuses.is_empty() && answered_count == 0 {
            return Ok(());
        }

        let mut collector = FanoutCollector::new(
            "local-node".to_owned(),
            local_vals.clone(),
            1_000,
            deadline,
        );

        let mut expected_unanswered = Vec::new();
        for i in 0..answered_count {
            let peer = format!("ans-{i}");
            collector
                .plan(&peer, vec!["local-node".to_owned(), peer.clone()])
                .expect("plan answered peer");
            collector
                .record_answer(&peer, vec![i as u64], format!("sig-{i}"), None, 2_000)
                .expect("record answer");
        }

        for (i, status) in remote_statuses.iter().copied().enumerate() {
            // Exact trichotomy on HopStatus predicates.
            let flags = usize::from(status.is_answer())
                + usize::from(status.is_policy_exclusion())
                + usize::from(status.leaves_partial());
            prop_assert_eq!(flags, 1);

            let peer = format!("rem-{i}");
            collector
                .plan(&peer, vec!["local-node".to_owned(), peer.clone()])
                .expect("plan remote peer");
            collector
                .record_status(&peer, status, 2_500)
                .expect("record non-answer status");
            if status.leaves_partial() {
                expected_unanswered.push(peer);
            }
        }

        prop_assert_eq!(collector.pending_count(), 0);
        let ans = collector.finish();
        prop_assert!(!ans.is_local_only());
        prop_assert_eq!(&ans.unanswered_peers, &expected_unanswered);
        prop_assert_eq!(ans.unanswered_count(), ans.unanswered_peers.len());
        if ans.unanswered_peers.is_empty() {
            prop_assert_eq!(ans.completeness, Some(Completeness::Complete));
            prop_assert!(ans.is_complete());
        } else {
            prop_assert_eq!(ans.completeness, Some(Completeness::Partial));
            prop_assert!(ans.is_partial());
        }

        // JSON round-trip preserves exact FanoutAnswer equality.
        let encoded = serde_json::to_vec(&ans).expect("serialize fanout answer");
        let decoded: FanoutAnswer<u64> =
            serde_json::from_slice(&encoded).expect("deserialize fanout answer");
        prop_assert_eq!(decoded, ans);
    }

    #[test]
    fn prop_fanout_collector_deadline_cutoff_errors_and_finish_at_limit(
        deadline in 5_000u64..=50_000u64,
        late_offset in 0u64..=5_000u64,
    ) {
        let mut collector: FanoutCollector<u64> =
            FanoutCollector::new("local".to_owned(), vec![1], 1_000, deadline);
        prop_assert_eq!(collector.deadline(), deadline);

        collector
            .plan("p1", vec!["local".to_owned(), "p1".to_owned()])
            .expect("plan p1");
        prop_assert_eq!(
            collector.plan("p1", vec!["local".to_owned(), "p1".to_owned()]),
            Err(FanoutError::DuplicatePeer("p1".to_owned()))
        );
        prop_assert_eq!(
            collector.record_status("unknown", HopStatus::Timeout, 2_000),
            Err(FanoutError::UnknownPeer("unknown".to_owned()))
        );
        prop_assert_eq!(
            collector.record_status("p1", HopStatus::Answered, 2_000),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            collector.record_status("p1", HopStatus::Empty, 2_000),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        );

        // Answer at or after deadline is converted to Timeout with dropped results.
        collector
            .record_answer("p1", vec![99], "sig-late".to_owned(), None, deadline + late_offset)
            .expect("late answer recorded as timeout");
        prop_assert_eq!(
            collector.record_status("p1", HopStatus::Unavailable, deadline),
            Err(FanoutError::AlreadyRecorded("p1".to_owned()))
        );

        let ans = collector.finish();
        prop_assert!(ans.is_partial());
        prop_assert_eq!(ans.results, vec![1]);
        prop_assert_eq!(ans.unanswered_peers, vec!["p1".to_owned()]);
        prop_assert_eq!(ans.provenance[1].status, HopStatus::Timeout);
        prop_assert_eq!(ans.provenance[1].responder_signature.clone(), None);

        // finish_at_limit drops unasked pending remotes and marks the answer Complete.
        let mut limit_collector: FanoutCollector<u64> =
            FanoutCollector::new("local".to_owned(), vec![1], 1_000, deadline);
        limit_collector.plan("asked", vec!["local".to_owned(), "asked".to_owned()]).expect("plan asked");
        limit_collector.plan("unasked", vec!["local".to_owned(), "unasked".to_owned()]).expect("plan unasked");
        limit_collector
            .record_answer("asked", vec![2], "sig-ok".to_owned(), None, deadline - 1)
            .expect("record asked");
        let lim_ans = limit_collector.finish_at_limit();
        prop_assert!(lim_ans.is_complete());
        prop_assert_eq!(lim_ans.results, vec![1, 2]);
        prop_assert_eq!(lim_ans.provenance.len(), 2);
        prop_assert!(lim_ans.unanswered_peers.is_empty());
    }

    #[test]
    fn prop_child_allocator_grants_drive_fanout_collector_with_budget_conservation(
        hops in 1u64..=4u64,
        peer_slots in 1u64..=6u64,
        work_budget in 10u64..=200u64,
        child_count in 1usize..=8usize,
    ) {
        let deadline = 20_000u64;
        let now = 10_000u64;
        let mut root_vec = BTreeMap::new();
        root_vec.insert(Dimension::Hops, hops);
        root_vec.insert(Dimension::PeerSlots, peer_slots);
        root_vec.insert(Dimension::Work, work_budget);

        let grant = Grant {
            request_id: RequestId([7u8; 32]),
            vector: root_vec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);
        prop_assert!(alloc.can_forward(now));
        prop_assert_eq!(alloc.remaining_hops(), hops);

        let mut collector: FanoutCollector<u64> =
            FanoutCollector::new("hub".to_owned(), Vec::new(), now, deadline);

        let mut allocated_children = 0u64;
        for idx in 0..child_count {
            let peer = format!("child-{idx}");
            collector
                .plan(&peer, vec!["hub".to_owned(), peer.clone()])
                .expect("plan child");

            let mut req_vec = BTreeMap::new();
            req_vec.insert(Dimension::Hops, hops - 1);
            req_vec.insert(Dimension::PeerSlots, 0);
            req_vec.insert(Dimension::Work, 10);

            match alloc.allocate(&peer, req_vec, now) {
                Ok(child_grant) => {
                    allocated_children += 1;
                    prop_assert_eq!(child_grant.deadline, deadline);
                    prop_assert!(child_grant.vector[&Dimension::Hops] < hops);
                    collector
                        .record_answer(&peer, vec![idx as u64], format!("sig-{idx}"), None, now + 10)
                        .expect("record child answer");
                }
                Err(AllocError::Exhausted(_)) => {
                    collector
                        .record_status(&peer, HopStatus::BudgetExhausted, now + 10)
                        .expect("record budget exhausted");
                }
                Err(other) => {
                    return Err(TestCaseError::fail(format!("unexpected alloc error: {other:?}")));
                }
            }
        }

        // Total allocated children can never exceed peer_slots or work_budget / 10.
        prop_assert!(allocated_children <= peer_slots);
        prop_assert!(allocated_children * 10 <= work_budget);

        let rem = alloc.remaining();
        prop_assert_eq!(rem[&Dimension::PeerSlots], peer_slots - allocated_children);
        prop_assert_eq!(rem[&Dimension::Work], work_budget - allocated_children * 10);

        let ans = collector.finish();
        prop_assert_eq!(ans.results.len() as u64, allocated_children);
        prop_assert_eq!(
            ans.unanswered_count(),
            child_count.saturating_sub(allocated_children as usize)
        );
    }
}
