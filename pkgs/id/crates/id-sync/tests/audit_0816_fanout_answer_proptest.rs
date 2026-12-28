//! Property-based audit tests for `id_sync::fanout_answer` covering
//! `HopStatus` tri-partition invariants, `FanoutCollector` planning and
//! error paths (`DuplicatePeer`, `UnknownPeer`, `AlreadyRecorded`,
//! `StatusNeedsResponse`), deadline cutoff enforcement, and `finish` vs
//! `finish_at_limit` completeness/provenance semantics (Refs #4406, Refs #25105).

use id_sync::fanout_answer::{
    Completeness, FanoutCollector, FanoutError, HopStatus,
};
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
    fn hop_status_tri_partition_is_mutually_exclusive_and_exhaustive(
        status in arb_hop_status(),
    ) {
        let a = status.is_answer();
        let p = status.is_policy_exclusion();
        let l = status.leaves_partial();

        // Exactly one of the three classifications must hold for every HopStatus.
        let count = usize::from(a) + usize::from(p) + usize::from(l);
        prop_assert_eq!(count, 1);
    }

    #[test]
    fn local_only_collector_has_none_completeness_and_single_local_provenance(
        local_results in prop::collection::vec(any::<u32>(), 0..16),
        local_at in any::<u64>(),
        deadline in any::<u64>(),
    ) {
        let collector = FanoutCollector::new(
            "local-peer".to_owned(),
            local_results.clone(),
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
        prop_assert_eq!(answer.completeness, None);
        prop_assert_eq!(answer.results.clone(), local_results);
        prop_assert_eq!(answer.unanswered_count(), 0);
        prop_assert_eq!(answer.provenance.len(), 1);
        prop_assert_eq!(answer.provenance[0].hop_index, 0);
    }

    #[test]
    fn collector_enforces_duplicate_unknown_already_recorded_and_status_needs_response(
        peer_count in 1usize..8,
        status in arb_non_answer_status(),
        at in 1u64..1000,
    ) {
        let mut collector: FanoutCollector<u32> =
            FanoutCollector::new("local".to_owned(), Vec::new(), 0, 10_000);

        for i in 0..peer_count {
            let pid = format!("peer-{i}");
            prop_assert_eq!(collector.plan(&pid, vec!["local".to_owned(), pid.clone()]), Ok(()));
            prop_assert_eq!(
                collector.plan(&pid, vec!["local".to_owned(), pid.clone()]),
                Err(FanoutError::DuplicatePeer(pid.clone()))
            );
        }
        prop_assert_eq!(collector.planned_count(), peer_count);
        prop_assert_eq!(collector.pending_count(), peer_count);

        // Unknown peer fails closed.
        prop_assert_eq!(
            collector.record_status("unknown-peer", status, at),
            Err(FanoutError::UnknownPeer("unknown-peer".to_owned()))
        );

        // `Answered` and `Empty` cannot be recorded via `record_status`.
        prop_assert_eq!(
            collector.record_status("peer-0", HopStatus::Answered, at),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            collector.record_status("peer-0", HopStatus::Empty, at),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        );

        // First valid status succeeds; second recording fails with AlreadyRecorded.
        prop_assert_eq!(collector.record_status("peer-0", status, at), Ok(()));
        prop_assert_eq!(collector.recorded_count(), 1);
        prop_assert_eq!(collector.pending_count(), peer_count - 1);
        prop_assert_eq!(
            collector.record_status("peer-0", status, at),
            Err(FanoutError::AlreadyRecorded("peer-0".to_owned()))
        );
    }

    #[test]
    fn late_answers_at_or_after_deadline_become_timeout_and_leave_answer_partial(
        deadline in 10u64..10_000,
        late_offset in 0u64..1000,
        payload in prop::collection::vec(any::<u32>(), 1..8),
    ) {
        let mut collector = FanoutCollector::new("local".to_owned(), vec![99u32], 0, deadline);
        prop_assert_eq!(collector.plan("remote-1", vec!["local".to_owned()]), Ok(()));

        let late_at = deadline.saturating_add(late_offset);
        prop_assert_eq!(
            collector.record_answer("remote-1", payload, "sig-late".to_owned(), None, late_at),
            Ok(())
        );

        let answer = collector.finish();
        prop_assert!(answer.is_partial());
        prop_assert_eq!(answer.completeness, Some(Completeness::Partial));
        // Late remote results must be dropped; only local result remains.
        prop_assert_eq!(answer.results, vec![99u32]);
        prop_assert_eq!(answer.unanswered_peers, vec!["remote-1".to_owned()]);
        prop_assert_eq!(answer.provenance.len(), 2);
        prop_assert_eq!(answer.provenance[1].status, HopStatus::Timeout);
        prop_assert_eq!(answer.provenance[1].responder_signature.clone(), None);
    }

    #[test]
    fn finish_vs_finish_at_limit_differ_on_unasked_pending_remotes(
        answered_vals in prop::collection::vec(any::<u32>(), 1..6),
        extra_pending in 1usize..6,
        deadline in 100u64..10_000,
    ) {
        let mut c_full = FanoutCollector::new("local".to_owned(), Vec::new(), 0, deadline);
        let mut c_limit = FanoutCollector::new("local".to_owned(), Vec::new(), 0, deadline);

        prop_assert_eq!(c_full.plan("p0", vec!["local".to_owned()]), Ok(()));
        prop_assert_eq!(c_limit.plan("p0", vec!["local".to_owned()]), Ok(()));
        for i in 1..=extra_pending {
            let pid = format!("p{i}");
            prop_assert_eq!(c_full.plan(&pid, vec!["local".to_owned()]), Ok(()));
            prop_assert_eq!(c_limit.plan(&pid, vec!["local".to_owned()]), Ok(()));
        }

        prop_assert_eq!(
            c_full.record_answer("p0", answered_vals.clone(), "sig0".to_owned(), None, deadline - 1),
            Ok(())
        );
        prop_assert_eq!(
            c_limit.record_answer("p0", answered_vals.clone(), "sig0".to_owned(), None, deadline - 1),
            Ok(())
        );

        // `finish()` turns unasked remotes into Timeout -> Partial.
        let ans_full = c_full.finish();
        prop_assert!(ans_full.is_partial());
        prop_assert_eq!(ans_full.unanswered_count(), extra_pending);
        prop_assert_eq!(ans_full.provenance.len(), 2 + extra_pending);

        // `finish_at_limit()` omits unasked remotes -> Complete.
        let ans_limit = c_limit.finish_at_limit();
        prop_assert!(ans_limit.is_complete());
        prop_assert_eq!(ans_limit.unanswered_count(), 0);
        prop_assert_eq!(ans_limit.provenance.len(), 2);
        prop_assert_eq!(ans_limit.results, answered_vals);
    }
}
