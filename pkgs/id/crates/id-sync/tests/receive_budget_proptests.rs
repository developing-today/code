//! Property-based tests for `id_sync::receive_budget`.
//!
//! Covers exact-fit acceptance, atomic rollback on denial, object-before-byte
//! precedence, conservation across multi-unit sequences, `u64::MAX` overflow
//! and underflow safety, and `ReceiveHeadroomMetrics` accounting/saturation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::revocation_freshness::FreshnessRefusal;
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

fn freshness_refusal_strategy() -> impl Strategy<Value = FreshnessRefusal> {
    prop_oneof![
        Just(FreshnessRefusal::NeverConfirmed),
        (0u64..=10_000u64, 0u64..=10_000u64).prop_map(|(age_secs, max_age_secs)| {
            FreshnessRefusal::Stale {
                age_secs,
                max_age_secs,
            }
        }),
        (0u64..=10_000u64, 0u64..=10_000u64).prop_map(|(confirmed_at, now)| {
            FreshnessRefusal::ConfirmedInFuture { confirmed_at, now }
        }),
        Just(FreshnessRefusal::Behind {
            missing: Vec::new(),
            lagging: Vec::new(),
        }),
        Just(FreshnessRefusal::Diverged { inputs: Vec::new() }),
    ]
}

#[test]
fn pause_codes_are_stable() {
    assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
    assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");
}

proptest! {
    #[test]
    fn accept_is_atomic_and_checks_objects_before_bytes(
        max_objects in any::<u64>(),
        max_bytes in any::<u64>(),
        req_objects in any::<u64>(),
        req_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let before = budget;
        let res = budget.accept(req_objects, req_bytes);

        if req_objects > max_objects {
            // Object limit always takes precedence, even if req_bytes > max_bytes too.
            prop_assert_eq!(res, Err(ReceivePause::ObjectLimit));
            prop_assert_eq!(budget, before);
        } else if req_bytes > max_bytes {
            prop_assert_eq!(res, Err(ReceivePause::ByteLimit));
            prop_assert_eq!(budget, before);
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

    #[test]
    fn multi_step_accepts_conserve_budget_without_underflow(
        init_objects in any::<u64>(),
        init_bytes in any::<u64>(),
        units in prop::collection::vec((any::<u64>(), any::<u64>()), 0..64),
    ) {
        let mut budget = ReceiveBudget::new(init_objects, init_bytes);
        let mut spent_objects: u128 = 0;
        let mut spent_bytes: u128 = 0;

        for (objs, bytes) in units {
            let before = budget;
            match budget.accept(objs, bytes) {
                Ok(()) => {
                    spent_objects += u128::from(objs);
                    spent_bytes += u128::from(bytes);
                }
                Err(_) => {
                    prop_assert_eq!(budget, before);
                }
            }
            prop_assert_eq!(
                u128::from(budget.remaining_objects()) + spent_objects,
                u128::from(init_objects)
            );
            prop_assert_eq!(
                u128::from(budget.remaining_bytes()) + spent_bytes,
                u128::from(init_bytes)
            );
            prop_assert_eq!(
                budget.is_exhausted(),
                budget.remaining_objects() == 0 || budget.remaining_bytes() == 0
            );
        }
    }

    #[test]
    fn recorded_pauses_and_freshness_refusals_match_exact_counts(
        init_objects in 0u64..=100u64,
        init_bytes in 0u64..=10_000u64,
        units in prop::collection::vec((0u64..=150u64, 0u64..=15_000u64), 0..40),
        refusals in prop::collection::vec(freshness_refusal_strategy(), 0..40),
    ) {
        let mut budget = ReceiveBudget::new(init_objects, init_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();

        let mut expected_obj_pauses: u64 = 0;
        let mut expected_byte_pauses: u64 = 0;
        for (objs, bytes) in units {
            match budget.accept_recorded(objs, bytes, &mut metrics) {
                Ok(()) => {}
                Err(ReceivePause::ObjectLimit) => expected_obj_pauses += 1,
                Err(ReceivePause::ByteLimit) => expected_byte_pauses += 1,
            }
        }

        let mut expected_never: u64 = 0;
        let mut expected_stale: u64 = 0;
        let mut expected_future: u64 = 0;
        let mut expected_behind: u64 = 0;
        let mut expected_diverged: u64 = 0;
        for refusal in &refusals {
            metrics.record_freshness_refusal(refusal);
            match refusal {
                FreshnessRefusal::NeverConfirmed => expected_never += 1,
                FreshnessRefusal::Stale { .. } => expected_stale += 1,
                FreshnessRefusal::ConfirmedInFuture { .. } => expected_future += 1,
                FreshnessRefusal::Behind { .. } => expected_behind += 1,
                FreshnessRefusal::Diverged { .. } => expected_diverged += 1,
            }
        }

        let snap = metrics.snapshot();
        prop_assert_eq!(snap, metrics);
        prop_assert_eq!(snap.receive_pause_count(ReceivePause::ObjectLimit), expected_obj_pauses);
        prop_assert_eq!(snap.receive_pause_count(ReceivePause::ByteLimit), expected_byte_pauses);
        prop_assert_eq!(snap.total_pauses(), expected_obj_pauses + expected_byte_pauses);

        prop_assert_eq!(snap.policy_view_never_confirmed, expected_never);
        prop_assert_eq!(snap.policy_view_stale, expected_stale);
        prop_assert_eq!(snap.policy_view_confirmed_in_future, expected_future);
        prop_assert_eq!(snap.policy_view_behind_required, expected_behind);
        prop_assert_eq!(snap.policy_view_diverged, expected_diverged);
        prop_assert_eq!(
            snap.total_freshness_refusals(),
            expected_never + expected_stale + expected_future + expected_behind + expected_diverged
        );
    }

    #[test]
    fn headroom_metrics_saturate_at_u64_max(
        refusal in freshness_refusal_strategy(),
    ) {
        let mut metrics = ReceiveHeadroomMetrics {
            object_limit: u64::MAX,
            byte_limit: u64::MAX,
            policy_view_never_confirmed: u64::MAX,
            policy_view_stale: u64::MAX,
            policy_view_confirmed_in_future: u64::MAX,
            policy_view_behind_required: u64::MAX,
            policy_view_diverged: u64::MAX,
        };
        let budget = ReceiveBudget::new(0, 0);

        metrics.record_receive_pause(&ReceivePause::ObjectLimit);
        metrics.record_receive_pause_with_headroom(&ReceivePause::ByteLimit, &budget);
        metrics.record_freshness_refusal(&refusal);

        prop_assert_eq!(metrics.object_limit, u64::MAX);
        prop_assert_eq!(metrics.byte_limit, u64::MAX);
        prop_assert_eq!(metrics.total_pauses(), u64::MAX);
        prop_assert_eq!(metrics.freshness_refusal_count(&refusal), u64::MAX);
        prop_assert_eq!(metrics.total_freshness_refusals(), u64::MAX);
    }
}
