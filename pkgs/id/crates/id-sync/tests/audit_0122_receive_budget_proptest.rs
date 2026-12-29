//! Property-based tests for `id_sync::receive_budget` (Crate Audit 1A, Run 0122).
//!
//! Covers `ReceiveBudget` atomic accept/deny semantics, object-before-byte
//! precedence, saturating `replenish`, preflight `can_accept`/`check`
//! agreement, and `ReceiveHeadroomMetrics` counter and reset invariants.

use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

proptest! {
    #[test]
    fn check_and_can_accept_agree_with_accept_atomicity(
        max_objects in any::<u64>(),
        max_bytes in any::<u64>(),
        req_objects in any::<u64>(),
        req_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let can = budget.can_accept(req_objects, req_bytes);
        let preflight = budget.check(req_objects, req_bytes);
        prop_assert_eq!(can, preflight.is_ok());

        let result = budget.accept(req_objects, req_bytes);
        prop_assert_eq!(result, preflight);

        match result {
            Ok(()) => {
                prop_assert!(req_objects <= max_objects);
                prop_assert!(req_bytes <= max_bytes);
                prop_assert_eq!(budget.remaining_objects(), max_objects - req_objects);
                prop_assert_eq!(budget.remaining_bytes(), max_bytes - req_bytes);
            }
            Err(pause) => {
                // Denied units leave budget completely unchanged.
                prop_assert_eq!(budget.remaining_objects(), max_objects);
                prop_assert_eq!(budget.remaining_bytes(), max_bytes);
                // Object limit is reported before byte limit.
                if req_objects > max_objects {
                    prop_assert_eq!(pause, ReceivePause::ObjectLimit);
                } else {
                    prop_assert_eq!(pause, ReceivePause::ByteLimit);
                }
            }
        }
    }

    #[test]
    fn replenish_saturates_without_wrapping(
        init_objects in any::<u64>(),
        init_bytes in any::<u64>(),
        add_objects in any::<u64>(),
        add_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(init_objects, init_bytes);
        budget.replenish(add_objects, add_bytes);
        prop_assert_eq!(
            budget.remaining_objects(),
            init_objects.saturating_add(add_objects)
        );
        prop_assert_eq!(
            budget.remaining_bytes(),
            init_bytes.saturating_add(add_bytes)
        );
        prop_assert_eq!(
            budget.is_exhausted(),
            budget.remaining_objects() == 0 || budget.remaining_bytes() == 0
        );
    }

    #[test]
    fn accept_recorded_tracks_exact_pause_counts_and_resets(
        max_objects in 0_u64..=100_u64,
        max_bytes in 0_u64..=10_000_u64,
        ops in proptest::collection::vec((0_u64..=60_u64, 0_u64..=6_000_u64), 0..32),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut expected_obj_pauses = 0_u64;
        let mut expected_byte_pauses = 0_u64;

        for (objs, bytes) in ops {
            match budget.accept_recorded(objs, bytes, &mut metrics) {
                Ok(()) => {}
                Err(ReceivePause::ObjectLimit) => {
                    expected_obj_pauses = expected_obj_pauses.saturating_add(1);
                }
                Err(ReceivePause::ByteLimit) => {
                    expected_byte_pauses = expected_byte_pauses.saturating_add(1);
                }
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
        let total = expected_obj_pauses.saturating_add(expected_byte_pauses);
        prop_assert_eq!(metrics.total_pauses(), total);
        prop_assert_eq!(metrics.total_freshness_refusals(), 0);
        prop_assert_eq!(metrics.total_events(), total);
        prop_assert_eq!(metrics.has_recorded_events(), total > 0);
        prop_assert_eq!(metrics.has_refusals(), metrics.has_recorded_events());
        prop_assert_eq!(metrics.snapshot(), metrics);

        metrics.reset();
        prop_assert_eq!(metrics, ReceiveHeadroomMetrics::new());
        prop_assert!(!metrics.has_recorded_events());
    }
}

#[test]
fn receive_pause_codes_are_stable() {
    assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
    assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");
}
