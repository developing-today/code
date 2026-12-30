//! Property-based tests for `id_sync::receive_budget` (Crate Audit 1A).
//!
//! Covers atomic accept/pause invariants, `check`/`can_accept` parity,
//! `ReceiveHeadroomMetrics` counter accuracy, `replenish` saturation, and
//! `u64::MAX` boundary handling. Refs #5800, #4406.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

proptest! {
    #[test]
    fn check_can_accept_and_atomic_pause_invariants_hold(
        max_obj in 0u64..=10_000,
        max_bytes in 0u64..=1_000_000,
        req_obj in 0u64..=15_000,
        req_bytes in 0u64..=1_500_000,
    ) {
        let mut budget = ReceiveBudget::new(max_obj, max_bytes);
        let before = budget;
        let check_res = budget.check(req_obj, req_bytes);
        prop_assert_eq!(budget.can_accept(req_obj, req_bytes), check_res.is_ok());

        let accept_res = budget.accept(req_obj, req_bytes);
        prop_assert_eq!(accept_res, check_res);

        match accept_res {
            Ok(()) => {
                prop_assert_eq!(budget.remaining_objects(), max_obj - req_obj);
                prop_assert_eq!(budget.remaining_bytes(), max_bytes - req_bytes);
            }
            Err(pause) => {
                prop_assert_eq!(budget, before);
                match pause {
                    ReceivePause::ObjectLimit => {
                        prop_assert!(req_obj > max_obj);
                        prop_assert_eq!(pause.code(), "object_limit");
                    }
                    ReceivePause::ByteLimit => {
                        prop_assert!(req_obj <= max_obj);
                        prop_assert!(req_bytes > max_bytes);
                        prop_assert_eq!(pause.code(), "byte_limit");
                    }
                }
            }
        }
    }

    #[test]
    fn accept_recorded_tracks_exact_pause_counts_and_reset(
        max_obj in 0u64..=50,
        max_bytes in 0u64..=5_000,
        chunks in prop::collection::vec((0u64..=20, 0u64..=2_000), 1..=25),
    ) {
        let mut budget = ReceiveBudget::new(max_obj, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut expected_obj_pauses = 0u64;
        let mut expected_byte_pauses = 0u64;

        for (objs, bytes) in chunks {
            match budget.accept_recorded(objs, bytes, &mut metrics) {
                Ok(()) => {}
                Err(ReceivePause::ObjectLimit) => expected_obj_pauses += 1,
                Err(ReceivePause::ByteLimit) => expected_byte_pauses += 1,
            }
        }

        prop_assert_eq!(
            metrics.receive_pause_count(ReceivePause::ObjectLimit),
            expected_obj_pauses
        );
        prop_assert_eq!(
            metrics.receive_pause_count(ReceivePause::ByteLimit),
            expected_byte_pauses
        );
        let total = expected_obj_pauses + expected_byte_pauses;
        prop_assert_eq!(metrics.total_pauses(), total);
        prop_assert_eq!(metrics.total_freshness_refusals(), 0);
        prop_assert_eq!(metrics.total_events(), total);
        prop_assert_eq!(metrics.has_recorded_events(), total > 0);
        prop_assert_eq!(metrics.has_refusals(), total > 0);
        prop_assert_eq!(metrics.snapshot(), metrics);

        metrics.reset();
        prop_assert_eq!(metrics.total_events(), 0);
        prop_assert!(!metrics.has_recorded_events());
    }

    #[test]
    fn replenish_saturates_without_wrap_and_exhaustion_is_accurate(
        init_obj in any::<u64>(),
        init_bytes in any::<u64>(),
        add_obj in any::<u64>(),
        add_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(init_obj, init_bytes);
        prop_assert_eq!(budget.is_exhausted(), init_obj == 0 || init_bytes == 0);

        budget.replenish(add_obj, add_bytes);
        prop_assert_eq!(budget.remaining_objects(), init_obj.saturating_add(add_obj));
        prop_assert_eq!(budget.remaining_bytes(), init_bytes.saturating_add(add_bytes));
        prop_assert_eq!(
            budget.is_exhausted(),
            budget.remaining_objects() == 0 || budget.remaining_bytes() == 0
        );
    }

    #[test]
    fn u64_max_exact_consumption_reaches_zero_without_reopening(
        split_obj in any::<u64>(),
        split_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(u64::MAX, u64::MAX);
        prop_assert_eq!(budget.accept(split_obj, split_bytes), Ok(()));
        let rem_obj = u64::MAX - split_obj;
        let rem_bytes = u64::MAX - split_bytes;
        prop_assert_eq!(budget.remaining_objects(), rem_obj);
        prop_assert_eq!(budget.remaining_bytes(), rem_bytes);

        prop_assert_eq!(budget.accept(rem_obj, rem_bytes), Ok(()));
        prop_assert!(budget.is_exhausted());
        prop_assert_eq!(budget.accept(1, 0), Err(ReceivePause::ObjectLimit));
        prop_assert_eq!(budget.accept(0, 1), Err(ReceivePause::ByteLimit));
    }
}
