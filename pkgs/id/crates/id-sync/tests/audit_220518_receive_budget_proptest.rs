//! Property-based tests for `id_sync::receive_budget`.
//!
//! Covers `ReceiveBudget` preflight/accept equivalence, atomic no-partial-charge
//! refusal, object-before-byte pause precedence, saturating `replenish`, and
//! `ReceiveHeadroomMetrics` counter accounting and reset invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

#[test]
fn pause_codes_are_stable() {
    assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
    assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");
}

proptest! {
    #[test]
    fn check_can_accept_and_accept_agree_with_atomic_no_partial_charge(
        max_objects in any::<u64>(),
        max_bytes in any::<u64>(),
        req_objects in any::<u64>(),
        req_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        prop_assert_eq!(budget.remaining_objects(), max_objects);
        prop_assert_eq!(budget.remaining_bytes(), max_bytes);
        prop_assert_eq!(budget.is_exhausted(), max_objects == 0 || max_bytes == 0);

        let before = budget;
        let check_res = budget.check(req_objects, req_bytes);
        prop_assert_eq!(budget, before);
        prop_assert_eq!(budget.can_accept(req_objects, req_bytes), check_res.is_ok());

        let expected = if req_objects > max_objects {
            Err(ReceivePause::ObjectLimit)
        } else if req_bytes > max_bytes {
            Err(ReceivePause::ByteLimit)
        } else {
            Ok(())
        };
        prop_assert_eq!(check_res, expected);

        let accept_res = budget.accept(req_objects, req_bytes);
        prop_assert_eq!(accept_res, expected);

        match accept_res {
            Ok(()) => {
                prop_assert_eq!(budget.remaining_objects(), max_objects - req_objects);
                prop_assert_eq!(budget.remaining_bytes(), max_bytes - req_bytes);
            }
            Err(_) => {
                // Denied units never partially debit either dimension.
                prop_assert_eq!(budget, before);
            }
        }
    }

    #[test]
    fn replenish_saturates_without_overflow(
        init_objs in any::<u64>(),
        init_bytes in any::<u64>(),
        add_objs in any::<u64>(),
        add_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(init_objs, init_bytes);
        budget.replenish(add_objs, add_bytes);
        prop_assert_eq!(budget.remaining_objects(), init_objs.saturating_add(add_objs));
        prop_assert_eq!(budget.remaining_bytes(), init_bytes.saturating_add(add_bytes));
    }

    #[test]
    fn accept_recorded_tracks_exact_pause_counts_and_resets(
        max_objects in 0u64..100,
        max_bytes in 0u64..1_000,
        units in prop::collection::vec((0u64..40, 0u64..400), 1..32),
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

        let snap = metrics.snapshot();
        prop_assert_eq!(snap, metrics);
        prop_assert_eq!(
            metrics.receive_pause_count(ReceivePause::ObjectLimit),
            expected_obj_pauses
        );
        prop_assert_eq!(
            metrics.receive_pause_count(ReceivePause::ByteLimit),
            expected_byte_pauses
        );
        prop_assert_eq!(
            metrics.total_pauses(),
            expected_obj_pauses + expected_byte_pauses
        );
        prop_assert_eq!(metrics.total_freshness_refusals(), 0);
        prop_assert_eq!(metrics.total_events(), metrics.total_pauses());
        prop_assert_eq!(metrics.has_recorded_events(), metrics.total_events() > 0);
        prop_assert_eq!(metrics.has_refusals(), metrics.has_recorded_events());

        metrics.reset();
        prop_assert_eq!(metrics, ReceiveHeadroomMetrics::default());
        prop_assert_eq!(metrics.total_events(), 0);
        prop_assert!(!metrics.has_recorded_events());
    }
}
