//! Property-based tests for `id_sync::receive_budget`.
//!
//! Covers `ReceiveBudget` conservation laws, atomic rollback on rejection,
//! `check`/`can_accept`/`accept` equivalence and `ObjectLimit`-before-`ByteLimit`
//! precedence, `is_exhausted` and `u64::MAX` boundary behavior, and
//! `ReceiveHeadroomMetrics` pause/freshness accounting, saturation, and reset.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::revocation_freshness::FreshnessRefusal;
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

fn arb_freshness_refusal() -> impl Strategy<Value = FreshnessRefusal> {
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
    fn budget_conservation_atomicity_and_preflight_equivalence(
        init_objects in 0u64..=10_000u64,
        init_bytes in 0u64..=1_000_000u64,
        ops in prop::collection::vec((0u64..=2_000u64, 0u64..=200_000u64), 0..=40),
    ) {
        let mut budget = ReceiveBudget::new(init_objects, init_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut spent_objects = 0u64;
        let mut spent_bytes = 0u64;
        let mut expected_obj_pauses = 0u64;
        let mut expected_byte_pauses = 0u64;

        for (objects, bytes) in ops {
            let before = budget;
            let preflight_ok = budget.can_accept(objects, bytes);
            let preflight_res = budget.check(objects, bytes);
            // Preflight methods must never mutate the budget.
            prop_assert_eq!(budget, before);
            prop_assert_eq!(preflight_ok, preflight_res.is_ok());

            let actual = budget.accept_recorded(objects, bytes, &mut metrics);
            prop_assert_eq!(actual, preflight_res);

            match actual {
                Ok(()) => {
                    spent_objects += objects;
                    spent_bytes += bytes;
                    prop_assert_eq!(budget.remaining_objects(), init_objects - spent_objects);
                    prop_assert_eq!(budget.remaining_bytes(), init_bytes - spent_bytes);
                }
                Err(pause) => {
                    // Rejected units never mutate either dimension.
                    prop_assert_eq!(budget, before);
                    match pause {
                        ReceivePause::ObjectLimit => {
                            prop_assert!(objects > before.remaining_objects());
                            prop_assert_eq!(pause.code(), "object_limit");
                            expected_obj_pauses += 1;
                        }
                        ReceivePause::ByteLimit => {
                            prop_assert!(objects <= before.remaining_objects());
                            prop_assert!(bytes > before.remaining_bytes());
                            prop_assert_eq!(pause.code(), "byte_limit");
                            expected_byte_pauses += 1;
                        }
                    }
                }
            }

            prop_assert_eq!(
                budget.is_exhausted(),
                budget.remaining_objects() == 0 || budget.remaining_bytes() == 0
            );
        }

        let snap = metrics.snapshot();
        prop_assert_eq!(snap.receive_pause_count(ReceivePause::ObjectLimit), expected_obj_pauses);
        prop_assert_eq!(snap.receive_pause_count(ReceivePause::ByteLimit), expected_byte_pauses);
        prop_assert_eq!(snap.total_pauses(), expected_obj_pauses + expected_byte_pauses);
        prop_assert_eq!(snap.total_freshness_refusals(), 0);
        prop_assert_eq!(snap.total_events(), expected_obj_pauses + expected_byte_pauses);
        prop_assert_eq!(snap.has_recorded_events(), snap.total_events() > 0);
    }

    #[test]
    fn object_limit_takes_precedence_and_u64_max_never_wraps(
        rem_objects in 0u64..=u64::MAX - 1,
        rem_bytes in 0u64..=u64::MAX - 1,
    ) {
        let mut budget = ReceiveBudget::new(rem_objects, rem_bytes);
        let before = budget;
        // Both dimensions exceed remaining capacity: ObjectLimit wins.
        prop_assert_eq!(
            budget.check(rem_objects + 1, rem_bytes + 1),
            Err(ReceivePause::ObjectLimit)
        );
        prop_assert_eq!(
            budget.accept(rem_objects + 1, rem_bytes + 1),
            Err(ReceivePause::ObjectLimit)
        );
        prop_assert_eq!(budget, before);

        // Exact fit always succeeds and zeroes remaining capacity.
        prop_assert_eq!(budget.accept(rem_objects, rem_bytes), Ok(()));
        prop_assert_eq!(budget.remaining_objects(), 0);
        prop_assert_eq!(budget.remaining_bytes(), 0);
        prop_assert!(budget.is_exhausted());

        // Zero-cost unit still succeeds on exhausted budget without underflow.
        prop_assert_eq!(budget.accept(0, 0), Ok(()));
    }

    #[test]
    fn headroom_metrics_tracks_freshness_refusals_saturates_and_resets(
        pauses in prop::collection::vec(
            prop_oneof![Just(ReceivePause::ObjectLimit), Just(ReceivePause::ByteLimit)],
            0..=30
        ),
        refusals in prop::collection::vec(arb_freshness_refusal(), 0..=30),
    ) {
        let mut metrics = ReceiveHeadroomMetrics::new();
        for p in &pauses {
            metrics.record_receive_pause(p);
        }
        for r in &refusals {
            metrics.record_freshness_refusal(r);
        }

        prop_assert_eq!(metrics.total_pauses(), pauses.len() as u64);
        prop_assert_eq!(metrics.total_freshness_refusals(), refusals.len() as u64);
        prop_assert_eq!(metrics.total_events(), (pauses.len() + refusals.len()) as u64);
        prop_assert_eq!(metrics.has_recorded_events(), !pauses.is_empty() || !refusals.is_empty());

        metrics.reset();
        prop_assert_eq!(metrics, ReceiveHeadroomMetrics::default());
        prop_assert_eq!(metrics.total_events(), 0);
        prop_assert!(!metrics.has_recorded_events());

        // Saturation check at u64::MAX must never overflow.
        let mut maxed = ReceiveHeadroomMetrics {
            object_limit: u64::MAX,
            byte_limit: u64::MAX,
            policy_view_never_confirmed: u64::MAX,
            policy_view_stale: u64::MAX,
            policy_view_confirmed_in_future: u64::MAX,
            policy_view_behind_required: u64::MAX,
            policy_view_diverged: u64::MAX,
        };
        maxed.record_receive_pause(&ReceivePause::ObjectLimit);
        maxed.record_freshness_refusal(&FreshnessRefusal::NeverConfirmed);
        prop_assert_eq!(maxed.object_limit, u64::MAX);
        prop_assert_eq!(maxed.policy_view_never_confirmed, u64::MAX);
        prop_assert_eq!(maxed.total_pauses(), u64::MAX);
        prop_assert_eq!(maxed.total_freshness_refusals(), u64::MAX);
        prop_assert_eq!(maxed.total_events(), u64::MAX);
    }
}
