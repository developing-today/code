//! Property-based audit suite for `receive_budget` (#5800).
//!
//! Covers:
//! - Exact-fit acceptance, object-before-byte pause precedence, and atomic
//!   all-or-nothing rejection (budget unchanged on `Err`).
//! - Equivalence between `can_accept`, `check`, and `accept`.
//! - Saturating `replenish` arithmetic near `u64::MAX` with zero overflow.
//! - `ReceiveHeadroomMetrics` monotonic pause accounting, snapshot value equality,
//!   and `reset()` clearing invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn check_can_accept_and_accept_agree_with_object_before_byte_precedence(
        max_objects in any::<u64>(),
        max_bytes in any::<u64>(),
        req_objects in any::<u64>(),
        req_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        prop_assert_eq!(budget.remaining_objects(), max_objects);
        prop_assert_eq!(budget.remaining_bytes(), max_bytes);
        prop_assert_eq!(budget.is_exhausted(), max_objects == 0 || max_bytes == 0);

        let expected = if req_objects > max_objects {
            Err(ReceivePause::ObjectLimit)
        } else if req_bytes > max_bytes {
            Err(ReceivePause::ByteLimit)
        } else {
            Ok(())
        };

        prop_assert_eq!(budget.check(req_objects, req_bytes), expected);
        prop_assert_eq!(budget.can_accept(req_objects, req_bytes), expected.is_ok());

        let result = budget.accept(req_objects, req_bytes);
        prop_assert_eq!(result, expected);

        match result {
            Ok(()) => {
                prop_assert_eq!(budget.remaining_objects(), max_objects - req_objects);
                prop_assert_eq!(budget.remaining_bytes(), max_bytes - req_bytes);
            }
            Err(pause) => {
                // Atomic rejection: neither dimension was partially charged.
                prop_assert_eq!(budget.remaining_objects(), max_objects);
                prop_assert_eq!(budget.remaining_bytes(), max_bytes);
                prop_assert!(!pause.code().is_empty());
            }
        }
    }

    #[test]
    fn replenish_saturates_near_u64_max_without_overflow(
        init_objects in (u64::MAX - 10_000)..=u64::MAX,
        init_bytes in (u64::MAX - 10_000)..=u64::MAX,
        add_objects in any::<u64>(),
        add_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(init_objects, init_bytes);
        budget.replenish(add_objects, add_bytes);
        prop_assert_eq!(budget.remaining_objects(), init_objects.saturating_add(add_objects));
        prop_assert_eq!(budget.remaining_bytes(), init_bytes.saturating_add(add_bytes));
    }

    #[test]
    fn accept_recorded_updates_metrics_only_on_pause_and_reset_clears_all(
        max_objects in 0u64..1_000,
        max_bytes in 0u64..100_000,
        steps in prop::collection::vec((0u64..500, 0u64..50_000), 1..32),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        prop_assert!(!metrics.has_recorded_events());
        prop_assert!(!metrics.has_refusals());
        prop_assert_eq!(metrics.total_events(), 0);

        let mut expected_obj_pauses = 0u64;
        let mut expected_byte_pauses = 0u64;

        for (objs, bytes) in steps {
            let before = budget;
            match budget.accept_recorded(objs, bytes, &mut metrics) {
                Ok(()) => {
                    prop_assert_eq!(budget.remaining_objects(), before.remaining_objects() - objs);
                    prop_assert_eq!(budget.remaining_bytes(), before.remaining_bytes() - bytes);
                }
                Err(ReceivePause::ObjectLimit) => {
                    expected_obj_pauses += 1;
                    prop_assert_eq!(budget, before);
                }
                Err(ReceivePause::ByteLimit) => {
                    expected_byte_pauses += 1;
                    prop_assert_eq!(budget, before);
                }
            }
        }

        let snap = metrics.snapshot();
        prop_assert_eq!(snap, metrics);
        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), expected_obj_pauses);
        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), expected_byte_pauses);
        prop_assert_eq!(metrics.total_pauses(), expected_obj_pauses + expected_byte_pauses);
        prop_assert_eq!(metrics.total_events(), metrics.total_pauses());
        prop_assert_eq!(metrics.has_recorded_events(), metrics.total_events() > 0);
        prop_assert_eq!(metrics.has_refusals(), metrics.has_recorded_events());

        metrics.reset();
        prop_assert_eq!(metrics, ReceiveHeadroomMetrics::new());
        prop_assert!(!metrics.has_recorded_events());
    }
}
