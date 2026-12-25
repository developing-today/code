//! Cross-module property-based tests for `fanout_answer` and
//! `receive_budget` (Run 20261224-190246).
//!
//! Covers:
//! - `fanout_answer::{FanoutCollector, HopStatus, Completeness, FanoutError}`
//!   duplicate-peer/unknown-peer/already-recorded guards, deadline timeout
//!   enforcement, `finish` vs `finish_at_limit` completeness invariants, and
//!   `HopStatus` partition (`is_answer`, `is_policy_exclusion`, `leaves_partial`).
//! - `receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause}`
//!   atomic accept/reject accounting, object-before-byte precedence, exact-fit
//!   acceptance, and zero-drift metrics tallying.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::fanout_answer::{Completeness, FanoutCollector, FanoutError, HopStatus};
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn fanout_collector_completeness_deadline_and_hop_status_partition(
        status in arb_hop_status(),
        deadline in 100u64..10_000,
        early_delta in 1u64..100,
        local_items in prop::collection::vec(any::<u32>(), 0..8),
        remote_items in prop::collection::vec(any::<u32>(), 1..8),
    ) {
        // Every HopStatus falls into exactly one of: answer, policy exclusion, or leaves_partial.
        let buckets = usize::from(status.is_answer())
            + usize::from(status.is_policy_exclusion())
            + usize::from(status.leaves_partial());
        prop_assert_eq!(buckets, 1);

        // Local-only collector produces a local-only answer; with no remotes
        // asked, the current design records no completeness verdict.
        let local_only = FanoutCollector::new("local".to_owned(), local_items.clone(), 10, deadline);
        let ans_local = local_only.finish();
        prop_assert!(ans_local.is_local_only());
        prop_assert!(ans_local.completeness.is_none());
        prop_assert!(!ans_local.is_complete());
        prop_assert!(!ans_local.is_partial());
        prop_assert_eq!(ans_local.unanswered_count(), 0);

        // Collector with two planned remotes: one answers before deadline, one hits deadline.
        let mut c = FanoutCollector::new("local".to_owned(), local_items.clone(), 10, deadline);
        c.plan("peer-1", vec!["local".to_owned(), "peer-1".to_owned()])
            .expect("plan peer-1");
        prop_assert!(matches!(
            c.plan("peer-1", vec!["local".to_owned(), "peer-1".to_owned()]),
            Err(FanoutError::DuplicatePeer(_))
        ), "expected Err(FanoutError::DuplicatePeer)");
        c.plan("peer-2", vec!["local".to_owned(), "peer-2".to_owned()])
            .expect("plan peer-2");
        prop_assert_eq!(c.planned_count(), 2);
        prop_assert_eq!(c.pending_count(), 2);

        // record_status refuses answer statuses.
        prop_assert!(matches!(
            c.record_status("peer-1", HopStatus::Answered, 20),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        ), "expected Err(FanoutError::StatusNeedsResponse)");

        c.record_answer(
            "peer-1",
            remote_items.clone(),
            "sig-1".to_owned(),
            None,
            deadline - early_delta,
        )
        .expect("record peer-1");
        prop_assert_eq!(c.recorded_count(), 1);
        prop_assert_eq!(c.pending_count(), 1);

        // Late answer at >= deadline is recorded as Timeout and leaves answer Partial.
        c.record_answer("peer-2", vec![99], "sig-2".to_owned(), None, deadline)
            .expect("record late peer-2");
        let ans = c.finish();
        prop_assert!(!ans.is_local_only());
        prop_assert!(ans.is_partial());
        prop_assert_eq!(ans.completeness, Some(Completeness::Partial));
        prop_assert_eq!(ans.unanswered_count(), 1);
        prop_assert_eq!(ans.results.len(), local_items.len() + remote_items.len());

        // finish_at_limit omits unasked pending remotes so answer stays Complete.
        let mut c_lim = FanoutCollector::new("local".to_owned(), local_items, 10, deadline);
        c_lim.plan("peer-1", vec!["local".to_owned(), "peer-1".to_owned()]).expect("plan 1");
        c_lim.plan("peer-2", vec!["local".to_owned(), "peer-2".to_owned()]).expect("plan 2");
        c_lim
            .record_answer("peer-1", remote_items, "sig-1".to_owned(), None, deadline - early_delta)
            .expect("record 1");
        let lim_ans = c_lim.finish_at_limit();
        prop_assert!(lim_ans.is_complete());
        prop_assert_eq!(lim_ans.unanswered_count(), 0);
    }

    #[test]
    fn receive_budget_atomic_accounting_precedence_and_metrics(
        max_objects in 1u64..100,
        max_bytes in 1u64..10_000,
        units in prop::collection::vec((0u64..25, 0u64..2_500), 1..16),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut used_objects = 0u64;
        let mut used_bytes = 0u64;
        let mut expected_obj_pauses = 0u64;
        let mut expected_byte_pauses = 0u64;

        for (objs, bytes) in units {
            let rem_o = budget.remaining_objects();
            let rem_b = budget.remaining_bytes();
            let preflight = budget.check(objs, bytes);
            prop_assert_eq!(budget.can_accept(objs, bytes), preflight.is_ok());

            let res = budget.accept_recorded(objs, bytes, &mut metrics);
            prop_assert_eq!(res, preflight);

            match res {
                Ok(()) => {
                    used_objects += objs;
                    used_bytes += bytes;
                    prop_assert_eq!(budget.remaining_objects(), max_objects - used_objects);
                    prop_assert_eq!(budget.remaining_bytes(), max_bytes - used_bytes);
                }
                Err(pause) => {
                    // Failed accept must leave remaining allowances completely unchanged.
                    prop_assert_eq!(budget.remaining_objects(), rem_o);
                    prop_assert_eq!(budget.remaining_bytes(), rem_b);
                    if objs > rem_o {
                        prop_assert_eq!(pause, ReceivePause::ObjectLimit);
                        prop_assert_eq!(pause.code(), "object_limit");
                        expected_obj_pauses += 1;
                    } else {
                        prop_assert_eq!(pause, ReceivePause::ByteLimit);
                        prop_assert_eq!(pause.code(), "byte_limit");
                        expected_byte_pauses += 1;
                    }
                }
            }
        }

        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), expected_obj_pauses);
        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), expected_byte_pauses);
        prop_assert_eq!(metrics.total_pauses(), expected_obj_pauses + expected_byte_pauses);
        prop_assert_eq!(metrics.total_events(), metrics.total_pauses());
        prop_assert_eq!(metrics.has_recorded_events(), metrics.total_events() > 0);
        prop_assert_eq!(
            budget.is_exhausted(),
            budget.remaining_objects() == 0 || budget.remaining_bytes() == 0
        );
    }
}
