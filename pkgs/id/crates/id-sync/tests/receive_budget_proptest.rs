//! Property-based tests for `id_sync::receive_budget` (#5800, #4406, #20785).
//!
//! Verifies local admission accounting invariants:
//! - Exact-fit acceptance and conservation of remaining object/byte allowances.
//! - Atomic denial with object-before-byte precedence (a refused unit leaves
//!   both dimensions strictly unchanged).
//! - Exhaustion predicate equivalence and zero-cost `(0, 0)` admission.
//! - `ReceiveHeadroomMetrics` lockstep tracking, snapshot identity, and
//!   `u64::MAX` saturation without wraparound or panic.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

fn arb_pause() -> impl Strategy<Value = ReceivePause> {
    prop_oneof![
        Just(ReceivePause::ObjectLimit),
        Just(ReceivePause::ByteLimit),
    ]
}

fn arb_charge() -> impl Strategy<Value = (u64, u64)> {
    (
        prop_oneof![
            Just(0_u64),
            Just(1_u64),
            1_u64..=64,
            Just(u64::MAX),
        ],
        prop_oneof![
            Just(0_u64),
            Just(1_u64),
            1_u64..=4096,
            Just(u64::MAX),
        ],
    )
}

proptest! {
    /// Any arbitrary stream of `(objects, bytes)` charges preserves exact
    /// conservation, atomic denial, object-before-byte precedence, and
    /// lockstep headroom metrics.
    #[test]
    fn receive_budget_conservation_and_precedence(
        max_objects in prop_oneof![Just(0_u64), 1_u64..=128, Just(u64::MAX)],
        max_bytes in prop_oneof![Just(0_u64), 1_u64..=8192, Just(u64::MAX)],
        charges in prop::collection::vec(arb_charge(), 0..48),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();

        let mut model_objects = max_objects;
        let mut model_bytes = max_bytes;
        let mut accepted_objects = 0_u128;
        let mut accepted_bytes = 0_u128;
        let mut expected_obj_pauses = 0_u64;
        let mut expected_byte_pauses = 0_u64;

        prop_assert_eq!(budget.remaining_objects(), max_objects);
        prop_assert_eq!(budget.remaining_bytes(), max_bytes);
        prop_assert_eq!(budget.is_exhausted(), max_objects == 0 || max_bytes == 0);

        for (objects, bytes) in charges {
            let before = budget;
            let outcome = budget.accept_recorded(objects, bytes, &mut metrics);

            if objects > model_objects {
                prop_assert_eq!(outcome, Err(ReceivePause::ObjectLimit));
                prop_assert_eq!(budget, before);
                expected_obj_pauses = expected_obj_pauses.saturating_add(1);
            } else if bytes > model_bytes {
                prop_assert_eq!(outcome, Err(ReceivePause::ByteLimit));
                prop_assert_eq!(budget, before);
                expected_byte_pauses = expected_byte_pauses.saturating_add(1);
            } else {
                prop_assert_eq!(outcome, Ok(()));
                model_objects -= objects;
                model_bytes -= bytes;
                accepted_objects += u128::from(objects);
                accepted_bytes += u128::from(bytes);
            }

            prop_assert_eq!(budget.remaining_objects(), model_objects);
            prop_assert_eq!(budget.remaining_bytes(), model_bytes);
            prop_assert_eq!(
                u128::from(budget.remaining_objects()) + accepted_objects,
                u128::from(max_objects)
            );
            prop_assert_eq!(
                u128::from(budget.remaining_bytes()) + accepted_bytes,
                u128::from(max_bytes)
            );
            prop_assert_eq!(
                budget.is_exhausted(),
                model_objects == 0 || model_bytes == 0
            );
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
                expected_obj_pauses.saturating_add(expected_byte_pauses)
            );
            prop_assert_eq!(metrics.snapshot(), metrics);
        }
    }

    /// An exact-fit transfer drains the budget to zero in both dimensions and
    /// still accepts a zero-cost `(0, 0)` charge without error.
    #[test]
    fn receive_budget_exact_fit_and_zero_cost(
        max_objects in any::<u64>(),
        max_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        prop_assert_eq!(budget.accept(max_objects, max_bytes), Ok(()));
        prop_assert_eq!(budget.remaining_objects(), 0);
        prop_assert_eq!(budget.remaining_bytes(), 0);
        prop_assert!(budget.is_exhausted());

        // Zero-cost charge always succeeds even when exhausted.
        prop_assert_eq!(budget.accept(0, 0), Ok(()));
        prop_assert_eq!(budget.remaining_objects(), 0);
        prop_assert_eq!(budget.remaining_bytes(), 0);

        // Any positive object charge reports ObjectLimit first, even with bytes > 0.
        prop_assert_eq!(budget.accept(1, 1), Err(ReceivePause::ObjectLimit));
        prop_assert_eq!(budget.accept(0, 1), Err(ReceivePause::ByteLimit));
    }

    /// Recording pauses saturates cleanly at `u64::MAX` and preserves stable
    /// machine codes.
    #[test]
    fn headroom_metrics_saturate_without_overflow(
        initial_obj in prop_oneof![Just(0_u64), Just(u64::MAX - 2), Just(u64::MAX)],
        initial_byte in prop_oneof![Just(0_u64), Just(u64::MAX - 2), Just(u64::MAX)],
        pauses in prop::collection::vec(arb_pause(), 0..16),
    ) {
        let mut metrics = ReceiveHeadroomMetrics {
            object_limit: initial_obj,
            byte_limit: initial_byte,
            ..ReceiveHeadroomMetrics::new()
        };
        let mut expected_obj = initial_obj;
        let mut expected_byte = initial_byte;

        for pause in pauses {
            match pause {
                ReceivePause::ObjectLimit => {
                    prop_assert_eq!(pause.code(), "object_limit");
                    expected_obj = expected_obj.saturating_add(1);
                }
                ReceivePause::ByteLimit => {
                    prop_assert_eq!(pause.code(), "byte_limit");
                    expected_byte = expected_byte.saturating_add(1);
                }
            }
            metrics.record_receive_pause(&pause);
            prop_assert_eq!(metrics.object_limit, expected_obj);
            prop_assert_eq!(metrics.byte_limit, expected_byte);
            prop_assert_eq!(
                metrics.total_pauses(),
                expected_obj.saturating_add(expected_byte)
            );
        }
    }
}
