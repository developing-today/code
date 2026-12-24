//! Property-based tests for [`id_sync::receive_budget`].
//!
//! Covers `ReceiveBudget` conservation invariants, exact-fit acceptance,
//! object-before-bytes refusal priority, atomic zero-charge on refusal,
//! `is_exhausted` boundary, and `ReceiveHeadroomMetrics` accounting for both
//! `ReceivePause` and `FreshnessRefusal`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::revocation_freshness::FreshnessRefusal;
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn receive_budget_conservation_and_atomic_refusal(
        max_objects in 0u64..=1_000,
        max_bytes in 0u64..=100_000,
        units in prop::collection::vec((0u64..=200, 0u64..=20_000), 0..32),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut accepted_objects = 0u64;
        let mut accepted_bytes = 0u64;
        let mut obj_pauses = 0u64;
        let mut byte_pauses = 0u64;

        for (objs, bytes) in units {
            let rem_o_before = budget.remaining_objects();
            let rem_b_before = budget.remaining_bytes();

            match budget.accept_recorded(objs, bytes, &mut metrics) {
                Ok(()) => {
                    accepted_objects += objs;
                    accepted_bytes += bytes;
                    prop_assert_eq!(budget.remaining_objects(), rem_o_before - objs);
                    prop_assert_eq!(budget.remaining_bytes(), rem_b_before - bytes);
                }
                Err(pause) => {
                    // Refusal must leave remaining budget completely unchanged.
                    prop_assert_eq!(budget.remaining_objects(), rem_o_before);
                    prop_assert_eq!(budget.remaining_bytes(), rem_b_before);

                    // Object limit has priority over byte limit when both exceed.
                    if objs > rem_o_before {
                        prop_assert_eq!(pause, ReceivePause::ObjectLimit);
                        obj_pauses += 1;
                    } else {
                        prop_assert!(bytes > rem_b_before);
                        prop_assert_eq!(pause, ReceivePause::ByteLimit);
                        byte_pauses += 1;
                    }
                }
            }

            // Conservation invariant holds after every step.
            prop_assert_eq!(accepted_objects + budget.remaining_objects(), max_objects);
            prop_assert_eq!(accepted_bytes + budget.remaining_bytes(), max_bytes);
            prop_assert_eq!(
                budget.is_exhausted(),
                budget.remaining_objects() == 0 || budget.remaining_bytes() == 0
            );
        }

        let snap = metrics.snapshot();
        prop_assert_eq!(snap.receive_pause_count(ReceivePause::ObjectLimit), obj_pauses);
        prop_assert_eq!(snap.receive_pause_count(ReceivePause::ByteLimit), byte_pauses);
        prop_assert_eq!(snap.total_pauses(), obj_pauses + byte_pauses);
    }

    #[test]
    fn receive_budget_exact_fit_succeeds_and_exhausts_both_dimensions(
        max_objects in 1u64..=10_000,
        max_bytes in 1u64..=1_000_000,
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        prop_assert!(!budget.is_exhausted());
        prop_assert_eq!(budget.accept(max_objects, max_bytes), Ok(()));
        prop_assert_eq!(budget.remaining_objects(), 0);
        prop_assert_eq!(budget.remaining_bytes(), 0);
        prop_assert!(budget.is_exhausted());
        prop_assert_eq!(budget.accept(1, 0), Err(ReceivePause::ObjectLimit));
        prop_assert_eq!(budget.accept(0, 1), Err(ReceivePause::ByteLimit));
    }

    #[test]
    fn receive_headroom_metrics_counts_freshness_refusals_accurately(
        counts in prop::array::uniform5(0u64..=10),
    ) {
        let refusals = [
            FreshnessRefusal::NeverConfirmed,
            FreshnessRefusal::Stale {
                age_secs: 100,
                max_age_secs: 60,
            },
            FreshnessRefusal::ConfirmedInFuture {
                confirmed_at: 20,
                now: 10,
            },
            FreshnessRefusal::Behind {
                missing: Vec::new(),
                lagging: Vec::new(),
            },
            FreshnessRefusal::Diverged { inputs: Vec::new() },
        ];

        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut expected_total = 0u64;
        for (idx, refusal) in refusals.iter().enumerate() {
            for _ in 0..counts[idx] {
                metrics.record_freshness_refusal(refusal);
            }
            expected_total += counts[idx];
            prop_assert_eq!(metrics.freshness_refusal_count(refusal), counts[idx]);
        }
        prop_assert_eq!(metrics.total_freshness_refusals(), expected_total);
        prop_assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
        prop_assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");
    }
}
