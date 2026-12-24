//! Property-based tests for [`id_sync::receive_budget`].
//!
//! Covers atomic accept conservation, exact-fit exhaustion, object-before-byte
//! pause precedence, and saturating `ReceiveHeadroomMetrics` accounting.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

proptest! {
    /// `ReceiveBudget::accept` is strictly atomic: on `Ok(())`, both remaining
    /// dimensions decrease by the exact charged amounts; on `Err(_)`, neither
    /// dimension changes, and object-limit is reported before byte-limit when
    /// both exceed remaining headroom.
    #[test]
    fn accept_is_atomic_and_object_limit_precedes_byte_limit(
        max_objects in 0u64..=1_000u64,
        max_bytes in 0u64..=100_000u64,
        req_objects in 0u64..=1_500u64,
        req_bytes in 0u64..=150_000u64,
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let res = budget.accept(req_objects, req_bytes);

        if req_objects > max_objects {
            prop_assert_eq!(res, Err(ReceivePause::ObjectLimit));
            prop_assert_eq!(budget.remaining_objects(), max_objects);
            prop_assert_eq!(budget.remaining_bytes(), max_bytes);
        } else if req_bytes > max_bytes {
            prop_assert_eq!(res, Err(ReceivePause::ByteLimit));
            prop_assert_eq!(budget.remaining_objects(), max_objects);
            prop_assert_eq!(budget.remaining_bytes(), max_bytes);
        } else {
            prop_assert_eq!(res, Ok(()));
            prop_assert_eq!(budget.remaining_objects(), max_objects - req_objects);
            prop_assert_eq!(budget.remaining_bytes(), max_bytes - req_bytes);
            prop_assert_eq!(
                budget.is_exhausted(),
                budget.remaining_objects() == 0 || budget.remaining_bytes() == 0
            );
        }
    }

    /// Charging an exact fit (`max_objects`, `max_bytes`) succeeds and leaves
    /// the budget exhausted with zero remaining headroom on both dimensions.
    #[test]
    fn exact_fit_succeeds_and_exhausts_budget(
        max_objects in 0u64..=u64::MAX,
        max_bytes in 0u64..=u64::MAX,
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        prop_assert_eq!(budget.accept(max_objects, max_bytes), Ok(()));
        prop_assert_eq!(budget.remaining_objects(), 0);
        prop_assert_eq!(budget.remaining_bytes(), 0);
        prop_assert!(budget.is_exhausted());
    }

    /// `accept_recorded` increments the exact pause counter in
    /// `ReceiveHeadroomMetrics` on every denial and saturates safely at `u64::MAX`.
    #[test]
    fn accept_recorded_tracks_and_saturates_pause_metrics(
        max_objects in 0u64..=100u64,
        max_bytes in 0u64..=10_000u64,
        ops in prop::collection::vec((0u64..=60u64, 0u64..=6_000u64), 1..=30),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut expected_obj_pauses = 0u64;
        let mut expected_byte_pauses = 0u64;

        for (objs, bytes) in ops {
            match budget.accept_recorded(objs, bytes, &mut metrics) {
                Ok(()) => {}
                Err(ReceivePause::ObjectLimit) => expected_obj_pauses += 1,
                Err(ReceivePause::ByteLimit) => expected_byte_pauses += 1,
            }
        }

        let snap = metrics.snapshot();
        prop_assert_eq!(snap.receive_pause_count(ReceivePause::ObjectLimit), expected_obj_pauses);
        prop_assert_eq!(snap.receive_pause_count(ReceivePause::ByteLimit), expected_byte_pauses);
        prop_assert_eq!(snap.total_pauses(), expected_obj_pauses.saturating_add(expected_byte_pauses));
        prop_assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
        prop_assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");

        // Saturation near u64::MAX never overflows.
        let mut sat = ReceiveHeadroomMetrics {
            object_limit: u64::MAX,
            byte_limit: u64::MAX,
            ..ReceiveHeadroomMetrics::new()
        };
        sat.record_receive_pause(&ReceivePause::ObjectLimit);
        sat.record_receive_pause(&ReceivePause::ByteLimit);
        prop_assert_eq!(sat.object_limit, u64::MAX);
        prop_assert_eq!(sat.byte_limit, u64::MAX);
        prop_assert_eq!(sat.total_pauses(), u64::MAX);
    }
}
