//! Property-based audit suite for `id_sync::receive_budget` (#5800).
//!
//! Covers:
//! - Exact-fit acceptance, object-before-byte pause precedence, and atomic
//!   all-or-nothing rejection (budget unchanged on `Err`).
//! - Equivalence across `can_accept`, `check`, and `accept`.
//! - Saturating `replenish` arithmetic near `u64::MAX` with zero overflow.
//! - `ReceiveHeadroomMetrics` pause counting, snapshot equality, and `reset()`.
//!
//! Refs #5800.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

fn arb_u64_edge() -> impl Strategy<Value = u64> {
    prop_oneof![
        Just(0u64),
        Just(1u64),
        Just(u64::MAX - 1),
        Just(u64::MAX),
        any::<u64>(),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn check_can_accept_and_accept_are_atomic_and_consistent(
        max_objects in arb_u64_edge(),
        max_bytes in arb_u64_edge(),
        req_objects in arb_u64_edge(),
        req_bytes in arb_u64_edge(),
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
            Err(_) => {
                prop_assert_eq!(budget.remaining_objects(), max_objects);
                prop_assert_eq!(budget.remaining_bytes(), max_bytes);
            }
        }
    }

    #[test]
    fn replenish_saturates_without_overflow(
        init_objects in arb_u64_edge(),
        init_bytes in arb_u64_edge(),
        add_objects in arb_u64_edge(),
        add_bytes in arb_u64_edge(),
    ) {
        let mut budget = ReceiveBudget::new(init_objects, init_bytes);
        budget.replenish(add_objects, add_bytes);
        prop_assert_eq!(budget.remaining_objects(), init_objects.saturating_add(add_objects));
        prop_assert_eq!(budget.remaining_bytes(), init_bytes.saturating_add(add_bytes));
    }

    #[test]
    fn accept_recorded_tracks_pause_metrics_and_resets_cleanly(
        max_objects in 0u64..200u64,
        max_bytes in 0u64..4_096u64,
        units in prop::collection::vec((0u64..80u64, 0u64..1_500u64), 1..25),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut expected_obj_pauses = 0u64;
        let mut expected_byte_pauses = 0u64;

        for (objs, bytes) in units {
            match budget.accept_recorded(objs, bytes, &mut metrics) {
                Ok(()) => {}
                Err(ReceivePause::ObjectLimit) => expected_obj_pauses += 1,
                Err(ReceivePause::ByteLimit) => expected_byte_pauses += 1,
            }
        }

        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), expected_obj_pauses);
        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), expected_byte_pauses);
        prop_assert_eq!(metrics.total_pauses(), expected_obj_pauses + expected_byte_pauses);
        prop_assert_eq!(metrics.total_events(), metrics.total_pauses());
        prop_assert_eq!(metrics.has_recorded_events(), metrics.total_events() > 0);
        prop_assert_eq!(metrics.has_refusals(), metrics.has_recorded_events());
        prop_assert_eq!(metrics.snapshot(), metrics);
        prop_assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
        prop_assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");

        metrics.reset();
        prop_assert_eq!(metrics, ReceiveHeadroomMetrics::new());
        prop_assert!(!metrics.has_recorded_events());
    }
}
