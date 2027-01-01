//! Property-based audit tests for `id_sync::receive_budget` covering
//! `accept_recorded` atomicity, `replenish` saturation at `u64::MAX`,
//! zero-sized unit identity, `record_receive_pause_with_headroom` parity,
//! and `ReceiveHeadroomMetrics` snapshot/reset accounting
//! (Refs #4406, Refs #25105).

use id_caps::revocation_freshness::FreshnessRefusal;
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

fn pause_strategy() -> impl Strategy<Value = ReceivePause> {
    prop_oneof![
        Just(ReceivePause::ObjectLimit),
        Just(ReceivePause::ByteLimit)
    ]
}

fn freshness_refusal_strategy() -> impl Strategy<Value = FreshnessRefusal> {
    prop_oneof![
        Just(FreshnessRefusal::NeverConfirmed),
        (any::<u64>(), any::<u64>()).prop_map(|(age_secs, max_age_secs)| {
            FreshnessRefusal::Stale {
                age_secs,
                max_age_secs,
            }
        }),
        (any::<u64>(), any::<u64>()).prop_map(|(confirmed_at, now)| {
            FreshnessRefusal::ConfirmedInFuture { confirmed_at, now }
        }),
        Just(FreshnessRefusal::Behind {
            missing: Vec::new(),
            lagging: Vec::new(),
        }),
        Just(FreshnessRefusal::Diverged { inputs: Vec::new() }),
    ]
}

proptest! {
    #[test]
    fn accept_recorded_matches_check_and_can_accept_without_partial_mutation(
        max_objects in any::<u64>(),
        max_bytes in any::<u64>(),
        req_objects in any::<u64>(),
        req_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();

        let expected_check = budget.check(req_objects, req_bytes);
        prop_assert_eq!(budget.can_accept(req_objects, req_bytes), expected_check.is_ok());

        let before = budget;
        let result = budget.accept_recorded(req_objects, req_bytes, &mut metrics);
        prop_assert_eq!(result, expected_check);

        match result {
            Ok(()) => {
                prop_assert_eq!(budget.remaining_objects(), max_objects - req_objects);
                prop_assert_eq!(budget.remaining_bytes(), max_bytes - req_bytes);
                prop_assert_eq!(metrics.total_pauses(), 0);
                prop_assert!(!metrics.has_recorded_events());
            }
            Err(pause) => {
                prop_assert_eq!(budget, before);
                prop_assert_eq!(metrics.receive_pause_count(pause), 1);
                prop_assert_eq!(metrics.total_pauses(), 1);
                prop_assert_eq!(metrics.total_events(), 1);
                prop_assert!(metrics.has_recorded_events());
                // has_refusals() is the back-compat alias of has_recorded_events():
                // a recorded receive pause counts (receive_budget.rs has_refusals).
                prop_assert!(metrics.has_refusals());
                let expected_code = match pause {
                    ReceivePause::ObjectLimit => "object_limit",
                    ReceivePause::ByteLimit => "byte_limit",
                };
                prop_assert_eq!(pause.code(), expected_code);
            }
        }
    }

    #[test]
    fn replenish_saturates_at_u64_max_and_restores_headroom(
        init_objects in any::<u64>(),
        init_bytes in any::<u64>(),
        add_objects in any::<u64>(),
        add_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(init_objects, init_bytes);
        budget.replenish(add_objects, add_bytes);

        let expected_objects = init_objects.saturating_add(add_objects);
        let expected_bytes = init_bytes.saturating_add(add_bytes);

        prop_assert_eq!(budget.remaining_objects(), expected_objects);
        prop_assert_eq!(budget.remaining_bytes(), expected_bytes);
        prop_assert_eq!(
            budget.is_exhausted(),
            expected_objects == 0 || expected_bytes == 0
        );

        // Exact replenished capacity is always accepted atomically.
        prop_assert_eq!(budget.accept(expected_objects, expected_bytes), Ok(()));
        prop_assert_eq!(budget.remaining_objects(), 0);
        prop_assert_eq!(budget.remaining_bytes(), 0);
        prop_assert!(budget.is_exhausted());
    }

    #[test]
    fn zero_sized_unit_always_succeeds_even_when_budget_exhausted(
        max_objects in any::<u64>(),
        max_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();

        prop_assert_eq!(budget.accept_recorded(0, 0, &mut metrics), Ok(()));
        prop_assert_eq!(budget.remaining_objects(), max_objects);
        prop_assert_eq!(budget.remaining_bytes(), max_bytes);
        prop_assert_eq!(metrics.total_events(), 0);

        // Drain completely, then verify (0, 0) still succeeds without recording a pause.
        prop_assert_eq!(budget.accept_recorded(max_objects, max_bytes, &mut metrics), Ok(()));
        prop_assert!(budget.is_exhausted());
        prop_assert_eq!(budget.accept_recorded(0, 0, &mut metrics), Ok(()));
        prop_assert_eq!(metrics.total_pauses(), 0);
    }

    #[test]
    fn metrics_accounting_snapshot_and_reset_hold_across_mixed_events(
        pauses in prop::collection::vec(pause_strategy(), 0..64),
        refusals in prop::collection::vec(freshness_refusal_strategy(), 0..64),
    ) {
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut expected_obj_pauses: u64 = 0;
        let mut expected_byte_pauses: u64 = 0;

        for pause in &pauses {
            metrics.record_receive_pause(pause);
            match pause {
                ReceivePause::ObjectLimit => {
                    expected_obj_pauses = expected_obj_pauses.saturating_add(1);
                }
                ReceivePause::ByteLimit => {
                    expected_byte_pauses = expected_byte_pauses.saturating_add(1);
                }
            }
        }
        for refusal in &refusals {
            metrics.record_freshness_refusal(refusal);
        }

        let expected_pauses = expected_obj_pauses.saturating_add(expected_byte_pauses);
        let expected_refusals = u64::try_from(refusals.len()).unwrap_or(u64::MAX);
        let expected_total = expected_pauses.saturating_add(expected_refusals);

        prop_assert_eq!(
            metrics.receive_pause_count(ReceivePause::ObjectLimit),
            expected_obj_pauses
        );
        prop_assert_eq!(
            metrics.receive_pause_count(ReceivePause::ByteLimit),
            expected_byte_pauses
        );
        prop_assert_eq!(metrics.total_pauses(), expected_pauses);
        prop_assert_eq!(metrics.total_freshness_refusals(), expected_refusals);
        prop_assert_eq!(metrics.total_events(), expected_total);
        prop_assert_eq!(metrics.has_recorded_events(), expected_total > 0);
        // has_refusals() aliases has_recorded_events(), so it covers pauses too.
        prop_assert_eq!(metrics.has_refusals(), expected_total > 0);

        let snap = metrics.snapshot();
        prop_assert_eq!(snap, metrics);

        metrics.reset();
        prop_assert_eq!(metrics, ReceiveHeadroomMetrics::default());
        prop_assert_eq!(metrics.total_events(), 0);
        prop_assert!(!metrics.has_recorded_events());
        prop_assert!(!metrics.has_refusals());
    }

    #[test]
    fn record_receive_pause_with_headroom_matches_direct_pause_recording(
        max_objects in any::<u64>(),
        max_bytes in any::<u64>(),
        pauses in prop::collection::vec(pause_strategy(), 1..32),
    ) {
        let budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut direct = ReceiveHeadroomMetrics::new();
        let mut with_headroom = ReceiveHeadroomMetrics::new();

        for pause in &pauses {
            direct.record_receive_pause(pause);
            with_headroom.record_receive_pause_with_headroom(pause, &budget);
        }

        prop_assert_eq!(with_headroom, direct);
        prop_assert_eq!(
            with_headroom.total_pauses(),
            u64::try_from(pauses.len()).unwrap_or(u64::MAX)
        );
    }
}
