//! Property-based audit tests for `id_sync::receive_budget` (Refs #5800).

use id_caps::revocation_freshness::FreshnessRefusal;
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

fn refusal_from_tag(tag: u8, a: u64, b: u64) -> FreshnessRefusal {
    match tag % 5 {
        0 => FreshnessRefusal::NeverConfirmed,
        1 => FreshnessRefusal::Stale {
            age_secs: a,
            max_age_secs: b,
        },
        2 => FreshnessRefusal::ConfirmedInFuture {
            confirmed_at: a,
            now: b,
        },
        3 => FreshnessRefusal::Behind {
            missing: Vec::new(),
            lagging: Vec::new(),
        },
        _ => FreshnessRefusal::Diverged { inputs: Vec::new() },
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn prop_check_matches_can_accept_and_accept_is_atomic(
        max_objects in any::<u64>(),
        max_bytes in any::<u64>(),
        objects in any::<u64>(),
        bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let before = budget;
        let can = budget.can_accept(objects, bytes);
        let check_res = budget.check(objects, bytes);
        prop_assert_eq!(can, check_res.is_ok());

        let accept_res = budget.accept(objects, bytes);
        prop_assert_eq!(accept_res, check_res);

        match accept_res {
            Ok(()) => {
                prop_assert_eq!(budget.remaining_objects(), max_objects - objects);
                prop_assert_eq!(budget.remaining_bytes(), max_bytes - bytes);
                prop_assert_eq!(
                    budget.is_exhausted(),
                    budget.remaining_objects() == 0 || budget.remaining_bytes() == 0
                );
            }
            Err(_) => {
                prop_assert_eq!(budget, before);
            }
        }
    }

    #[test]
    fn prop_object_limit_precedes_byte_limit_when_both_exceeded(
        max_objects in 0u64..u64::MAX,
        max_bytes in 0u64..u64::MAX,
        extra_objects in 1u64..1_000,
        extra_bytes in 1u64..1_000,
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let before = budget;
        let req_objects = max_objects.saturating_add(extra_objects);
        let req_bytes = max_bytes.saturating_add(extra_bytes);
        prop_assume!(req_objects > max_objects && req_bytes > max_bytes);

        prop_assert_eq!(
            budget.check(req_objects, req_bytes),
            Err(ReceivePause::ObjectLimit)
        );
        prop_assert_eq!(
            budget.accept(req_objects, req_bytes),
            Err(ReceivePause::ObjectLimit)
        );
        prop_assert_eq!(budget, before);
    }

    #[test]
    fn prop_replenish_saturates_without_wrapping(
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
        prop_assert!(budget.remaining_objects() >= init_objects);
        prop_assert!(budget.remaining_bytes() >= init_bytes);
        prop_assert_eq!(
            budget.is_exhausted(),
            budget.remaining_objects() == 0 || budget.remaining_bytes() == 0
        );
    }

    #[test]
    fn prop_sequence_conservation_of_headroom_and_metrics(
        init_objects in 0u64..5_000,
        init_bytes in 0u64..50_000,
        ops in prop::collection::vec((0u64..500, 0u64..5_000), 1..40),
    ) {
        let mut budget = ReceiveBudget::new(init_objects, init_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut spent_objects = 0u64;
        let mut spent_bytes = 0u64;
        let mut obj_pauses = 0u64;
        let mut byte_pauses = 0u64;

        for (objects, bytes) in ops {
            let before = budget;
            match budget.accept_recorded(objects, bytes, &mut metrics) {
                Ok(()) => {
                    spent_objects = spent_objects.saturating_add(objects);
                    spent_bytes = spent_bytes.saturating_add(bytes);
                }
                Err(ReceivePause::ObjectLimit) => {
                    obj_pauses = obj_pauses.saturating_add(1);
                    prop_assert_eq!(budget, before);
                }
                Err(ReceivePause::ByteLimit) => {
                    byte_pauses = byte_pauses.saturating_add(1);
                    prop_assert_eq!(budget, before);
                }
            }
        }

        prop_assert_eq!(
            spent_objects.saturating_add(budget.remaining_objects()),
            init_objects
        );
        prop_assert_eq!(
            spent_bytes.saturating_add(budget.remaining_bytes()),
            init_bytes
        );
        prop_assert_eq!(
            metrics.receive_pause_count(ReceivePause::ObjectLimit),
            obj_pauses
        );
        prop_assert_eq!(
            metrics.receive_pause_count(ReceivePause::ByteLimit),
            byte_pauses
        );
        prop_assert_eq!(
            metrics.total_pauses(),
            obj_pauses.saturating_add(byte_pauses)
        );
        prop_assert_eq!(metrics.total_freshness_refusals(), 0);
        prop_assert_eq!(metrics.total_events(), metrics.total_pauses());
        prop_assert_eq!(metrics.has_recorded_events(), metrics.total_events() > 0);
        prop_assert_eq!(metrics.has_refusals(), metrics.has_recorded_events());
    }

    #[test]
    fn prop_metrics_freshness_refusals_snapshot_and_reset(
        tags in prop::collection::vec((any::<u8>(), any::<u64>(), any::<u64>()), 0..48),
        pauses in prop::collection::vec(any::<bool>(), 0..32),
    ) {
        let mut metrics = ReceiveHeadroomMetrics::new();
        for is_obj in &pauses {
            let pause = if *is_obj {
                ReceivePause::ObjectLimit
            } else {
                ReceivePause::ByteLimit
            };
            metrics.record_receive_pause(&pause);
        }
        for &(tag, a, b) in &tags {
            let refusal = refusal_from_tag(tag, a, b);
            metrics.record_freshness_refusal(&refusal);
        }

        let snap = metrics.snapshot();
        prop_assert_eq!(snap, metrics);
        let Ok(expected_pauses) = u64::try_from(pauses.len()) else {
            return Err(TestCaseError::fail("pause length exceeds u64"));
        };
        let Ok(expected_refusals) = u64::try_from(tags.len()) else {
            return Err(TestCaseError::fail("refusal length exceeds u64"));
        };
        prop_assert_eq!(snap.total_pauses(), expected_pauses);
        prop_assert_eq!(snap.total_freshness_refusals(), expected_refusals);
        prop_assert_eq!(
            snap.total_events(),
            expected_pauses.saturating_add(expected_refusals)
        );
        prop_assert_eq!(snap.has_recorded_events(), snap.total_events() > 0);
        prop_assert_eq!(snap.has_refusals(), snap.has_recorded_events());

        metrics.reset();
        prop_assert_eq!(metrics, ReceiveHeadroomMetrics::default());
        prop_assert_eq!(metrics.total_events(), 0);
        prop_assert!(!metrics.has_recorded_events());
    }
}

#[test]
fn boundary_u64_max_metrics_and_budget_do_not_overflow() {
    let mut metrics = ReceiveHeadroomMetrics {
        object_limit: u64::MAX,
        byte_limit: u64::MAX,
        policy_view_never_confirmed: u64::MAX,
        policy_view_stale: u64::MAX,
        policy_view_confirmed_in_future: u64::MAX,
        policy_view_behind_required: u64::MAX,
        policy_view_diverged: u64::MAX,
    };

    metrics.record_receive_pause(&ReceivePause::ObjectLimit);
    metrics.record_receive_pause(&ReceivePause::ByteLimit);
    metrics.record_freshness_refusal(&FreshnessRefusal::NeverConfirmed);

    assert_eq!(metrics.total_pauses(), u64::MAX);
    assert_eq!(metrics.total_freshness_refusals(), u64::MAX);
    assert_eq!(metrics.total_events(), u64::MAX);
    assert!(metrics.has_recorded_events());
    assert!(metrics.has_refusals());
    assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
    assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");

    let mut budget = ReceiveBudget::new(u64::MAX, u64::MAX);
    budget.replenish(u64::MAX, u64::MAX);
    assert_eq!(budget.remaining_objects(), u64::MAX);
    assert_eq!(budget.remaining_bytes(), u64::MAX);
    assert!(!budget.is_exhausted());
    assert_eq!(budget.accept(u64::MAX, u64::MAX), Ok(()));
    assert!(budget.is_exhausted());
}
