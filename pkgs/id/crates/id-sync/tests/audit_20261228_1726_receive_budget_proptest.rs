//! Property-based audit suite for `id_sync::receive_budget` (Run 1726).
//!
//! Covers `ReceiveBudget` atomic admission, `can_accept`/`check`/`accept` agreement,
//! object-before-byte precedence, exact-fit exhaustion, saturating `replenish`, and
//! `ReceiveHeadroomMetrics` saturating totals across all `ReceivePause` and
//! `FreshnessRefusal` variants.

use id_caps::revocation_freshness::FreshnessRefusal;
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

proptest! {
    #[test]
    fn receive_budget_check_matches_accept_and_refusal_is_atomic(
        max_objects in any::<u64>(),
        max_bytes in any::<u64>(),
        req_objects in any::<u64>(),
        req_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let before = budget;

        let can = budget.can_accept(req_objects, req_bytes);
        let preflight = budget.check(req_objects, req_bytes);
        // Preflight checks never mutate headroom.
        prop_assert_eq!(budget, before);
        prop_assert_eq!(can, preflight.is_ok());

        let expected = if req_objects > max_objects {
            Err(ReceivePause::ObjectLimit)
        } else if req_bytes > max_bytes {
            Err(ReceivePause::ByteLimit)
        } else {
            Ok(())
        };
        prop_assert_eq!(preflight, expected);

        let mut metrics = ReceiveHeadroomMetrics::new();
        let outcome = budget.accept_recorded(req_objects, req_bytes, &mut metrics);
        prop_assert_eq!(outcome, expected);

        match outcome {
            Ok(()) => {
                prop_assert_eq!(budget.remaining_objects(), max_objects - req_objects);
                prop_assert_eq!(budget.remaining_bytes(), max_bytes - req_bytes);
                prop_assert_eq!(metrics.total_events(), 0);
                prop_assert!(!metrics.has_recorded_events());
            }
            Err(pause) => {
                // Denied units never partially deduct either dimension.
                prop_assert_eq!(budget, before);
                prop_assert_eq!(metrics.receive_pause_count(pause), 1);
                prop_assert_eq!(metrics.total_pauses(), 1);
                prop_assert_eq!(metrics.total_events(), 1);
                prop_assert!(metrics.has_recorded_events());
                prop_assert!(metrics.has_refusals());
            }
        }
    }

    #[test]
    fn receive_budget_sequence_conserves_spent_plus_remaining_and_saturates_replenish(
        init_obj in 0_u64..1_000_000_u64,
        init_bytes in 0_u64..1_000_000_u64,
        ops in prop::collection::vec((any::<bool>(), 0_u64..50_000_u64, 0_u64..50_000_u64), 0..100),
    ) {
        let mut budget = ReceiveBudget::new(init_obj, init_bytes);
        let mut expected_obj = init_obj;
        let mut expected_bytes = init_bytes;

        for (is_replenish, o, b) in ops {
            if is_replenish {
                budget.replenish(o, b);
                expected_obj = expected_obj.saturating_add(o);
                expected_bytes = expected_bytes.saturating_add(b);
            } else {
                let res = budget.accept(o, b);
                if o <= expected_obj && b <= expected_bytes {
                    prop_assert_eq!(res, Ok(()));
                    expected_obj -= o;
                    expected_bytes -= b;
                } else {
                    prop_assert!(res.is_err());
                }
            }
            prop_assert_eq!(budget.remaining_objects(), expected_obj);
            prop_assert_eq!(budget.remaining_bytes(), expected_bytes);
            prop_assert_eq!(budget.is_exhausted(), expected_obj == 0 || expected_bytes == 0);
        }
    }

    #[test]
    fn receive_headroom_metrics_counts_and_reset_invariants(
        events in prop::collection::vec(0_u8..7_u8, 0..120),
    ) {
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut expected_pauses = 0_u64;
        let mut expected_freshness = 0_u64;

        let never = FreshnessRefusal::NeverConfirmed;
        let stale = FreshnessRefusal::Stale {
            age_secs: 90,
            max_age_secs: 30,
        };
        let future = FreshnessRefusal::ConfirmedInFuture {
            confirmed_at: 20,
            now: 10,
        };
        let behind = FreshnessRefusal::Behind {
            missing: Vec::new(),
            lagging: Vec::new(),
        };
        let diverged = FreshnessRefusal::Diverged { inputs: Vec::new() };

        for kind in events {
            match kind {
                0 => {
                    metrics.record_receive_pause(&ReceivePause::ObjectLimit);
                    expected_pauses += 1;
                }
                1 => {
                    metrics.record_receive_pause(&ReceivePause::ByteLimit);
                    expected_pauses += 1;
                }
                2 => {
                    metrics.record_freshness_refusal(&never);
                    expected_freshness += 1;
                }
                3 => {
                    metrics.record_freshness_refusal(&stale);
                    expected_freshness += 1;
                }
                4 => {
                    metrics.record_freshness_refusal(&future);
                    expected_freshness += 1;
                }
                5 => {
                    metrics.record_freshness_refusal(&behind);
                    expected_freshness += 1;
                }
                _ => {
                    metrics.record_freshness_refusal(&diverged);
                    expected_freshness += 1;
                }
            }
        }

        let snap = metrics.snapshot();
        prop_assert_eq!(snap.total_pauses(), expected_pauses);
        prop_assert_eq!(snap.total_freshness_refusals(), expected_freshness);
        prop_assert_eq!(snap.total_events(), expected_pauses + expected_freshness);
        prop_assert_eq!(snap.has_recorded_events(), snap.total_events() > 0);
        prop_assert_eq!(snap.has_refusals(), snap.has_recorded_events());

        metrics.reset();
        prop_assert_eq!(metrics, ReceiveHeadroomMetrics::new());
        prop_assert_eq!(metrics.total_events(), 0);
        prop_assert!(!metrics.has_recorded_events());
    }
}

#[test]
fn receive_budget_and_metrics_saturate_at_u64_max() {
    assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
    assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");

    let mut budget = ReceiveBudget::new(u64::MAX, u64::MAX);
    budget.replenish(1, 1);
    assert_eq!(budget.remaining_objects(), u64::MAX);
    assert_eq!(budget.remaining_bytes(), u64::MAX);
    assert_eq!(budget.accept(u64::MAX, u64::MAX), Ok(()));
    assert!(budget.is_exhausted());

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
    assert_eq!(metrics.object_limit, u64::MAX);
    assert_eq!(metrics.total_pauses(), u64::MAX);
    assert_eq!(metrics.total_freshness_refusals(), u64::MAX);
    assert_eq!(metrics.total_events(), u64::MAX);
}
