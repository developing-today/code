#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_sync::receive_budget`.
//!
//! Covers atomic accept/reject accounting, object-before-byte pause precedence,
//! saturating replenish and headroom metric counters (`u64::MAX` boundaries),
//! preflight `can_accept`/`check` agreement with `accept`, and reset invariants.
//!
//! Refs #4406, #20785.

use id_caps::revocation_freshness::FreshnessRefusal;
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
    #[test]
    fn prop_preflight_matches_accept_and_failed_accept_is_atomic(
        max_objects in arb_u64_edge(),
        max_bytes in arb_u64_edge(),
        req_objects in arb_u64_edge(),
        req_bytes in arb_u64_edge(),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let before = budget;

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
                // Failed accept must leave both dimensions untouched.
                prop_assert_eq!(budget, before);
                prop_assert!(!pause.code().is_empty());
            }
        }
    }

    #[test]
    fn prop_replenish_saturates_at_u64_max(
        init_objects in arb_u64_edge(),
        init_bytes in arb_u64_edge(),
        add_objects in arb_u64_edge(),
        add_bytes in arb_u64_edge(),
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
    }

    #[test]
    fn prop_sequential_accepts_conserve_budget_and_record_metrics(
        max_objects in 0u64..=1_000,
        max_bytes in 0u64..=100_000,
        units in prop::collection::vec((0u64..=200, 0u64..=25_000), 1..=25),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut spent_objects = 0u64;
        let mut spent_bytes = 0u64;
        let mut obj_pauses = 0u64;
        let mut byte_pauses = 0u64;

        for (objs, bytes) in units {
            let before = budget;
            match budget.accept_recorded(objs, bytes, &mut metrics) {
                Ok(()) => {
                    spent_objects += objs;
                    spent_bytes += bytes;
                }
                Err(ReceivePause::ObjectLimit) => {
                    prop_assert_eq!(budget, before);
                    obj_pauses += 1;
                }
                Err(ReceivePause::ByteLimit) => {
                    prop_assert_eq!(budget, before);
                    byte_pauses += 1;
                }
            }
        }

        prop_assert_eq!(budget.remaining_objects() + spent_objects, max_objects);
        prop_assert_eq!(budget.remaining_bytes() + spent_bytes, max_bytes);
        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), obj_pauses);
        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), byte_pauses);
        prop_assert_eq!(metrics.total_pauses(), obj_pauses + byte_pauses);
        prop_assert_eq!(metrics.total_freshness_refusals(), 0);
        prop_assert_eq!(metrics.total_events(), obj_pauses + byte_pauses);
        prop_assert_eq!(metrics.has_refusals(), (obj_pauses + byte_pauses) > 0);
        prop_assert_eq!(metrics.snapshot(), metrics);

        metrics.reset();
        prop_assert_eq!(metrics, ReceiveHeadroomMetrics::new());
        prop_assert!(!metrics.has_refusals());
    }

    #[test]
    fn prop_metrics_saturate_without_overflow_and_track_freshness(
        obj_start in arb_u64_edge(),
        byte_start in arb_u64_edge(),
        never_confirmed_start in arb_u64_edge(),
    ) {
        let mut metrics = ReceiveHeadroomMetrics {
            object_limit: obj_start,
            byte_limit: byte_start,
            policy_view_never_confirmed: never_confirmed_start,
            ..ReceiveHeadroomMetrics::new()
        };

        metrics.record_receive_pause(&ReceivePause::ObjectLimit);
        metrics.record_receive_pause(&ReceivePause::ByteLimit);
        metrics.record_freshness_refusal(&FreshnessRefusal::NeverConfirmed);

        prop_assert_eq!(
            metrics.receive_pause_count(ReceivePause::ObjectLimit),
            obj_start.saturating_add(1)
        );
        prop_assert_eq!(
            metrics.receive_pause_count(ReceivePause::ByteLimit),
            byte_start.saturating_add(1)
        );
        prop_assert_eq!(
            metrics.freshness_refusal_count(&FreshnessRefusal::NeverConfirmed),
            never_confirmed_start.saturating_add(1)
        );
        prop_assert_eq!(
            metrics.total_pauses(),
            obj_start
                .saturating_add(1)
                .saturating_add(byte_start.saturating_add(1))
        );
        prop_assert!(metrics.has_refusals());
    }
}
