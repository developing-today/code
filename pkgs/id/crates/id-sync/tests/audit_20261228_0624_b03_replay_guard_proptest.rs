//! Property-based tests for `id_sync::federation::slices::b03_replay_guard`:
//! malformed all-zero event-ID rejection, at-most-once replay and binding
//! conflict detection, freshness-window boundaries, fail-closed clock
//! regression, and capacity saturation/pruning recovery.

use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn malformed_zero_event_id_is_rejected_without_mutating_state(
        payload_digest in any::<[u8; 32]>(),
        issued_at in any::<u64>(),
        now in any::<u64>(),
        max_age in 0_u64..=10_000_u64,
        max_future_skew in 0_u64..=1_000_u64,
        capacity in 1_usize..=16_usize,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, capacity);
        let zero_event = PresentedEvent {
            event_id: [0_u8; 32],
            payload_digest,
            issued_at,
        };
        let err = guard.admit(zero_event, now);
        prop_assert_eq!(err, Err(ReplayError::MalformedEnvelope { event_id: [0_u8; 32] }));
        prop_assert_eq!(guard.ledger_len(), 0);
        prop_assert_eq!(guard.remaining_capacity(), capacity);
        prop_assert_eq!(guard.highest_now(), None);
        prop_assert!(!guard.contains(&[0_u8; 32]));
    }

    #[test]
    fn at_most_once_replay_and_binding_conflict_detection(
        id_byte in 1_u8..=255_u8,
        payload_a in any::<[u8; 32]>(),
        xor_mask in 1_u8..=255_u8,
        issued_at in 100_u64..=50_000_u64,
        max_age in 10_u64..=5_000_u64,
        skew in 0_u64..=500_u64,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew: skew,
        };
        let mut guard = ReplayGuard::new(window, 8);
        let event_id = [id_byte; 32];
        let event = PresentedEvent {
            event_id,
            payload_digest: payload_a,
            issued_at,
        };

        let accepted = match guard.admit(event, issued_at) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(format!("initial admit failed: {err:?}"))),
        };
        prop_assert_eq!(accepted.event_id, event_id);
        prop_assert_eq!(accepted.payload_digest, payload_a);
        prop_assert_eq!(accepted.issued_at, issued_at);
        prop_assert_eq!(accepted.fresh_until, window.fresh_until(issued_at));
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert!(guard.contains(&event_id));
        prop_assert_eq!(guard.highest_now(), Some(issued_at));

        // Exact replay inside freshness window returns ReplayError::Replay.
        let replay_now = issued_at.saturating_add(max_age / 2);
        prop_assert_eq!(
            guard.admit(event, replay_now),
            Err(ReplayError::Replay {
                event_id,
                first_seen_at: issued_at,
            })
        );

        // Same event_id with mutated payload_digest returns BindingConflict.
        let mut payload_b = payload_a;
        payload_b[0] ^= xor_mask;
        let conflicting = PresentedEvent {
            event_id,
            payload_digest: payload_b,
            issued_at,
        };
        prop_assert_eq!(
            guard.admit(conflicting, replay_now),
            Err(ReplayError::BindingConflict {
                event_id,
                first_seen_at: issued_at,
            })
        );
    }

    #[test]
    fn freshness_bounds_and_clock_regression_fail_closed(
        now in 1_000_u64..=50_000_u64,
        max_age in 10_u64..=500_u64,
        max_future_skew in 0_u64..=200_u64,
        extra in 1_u64..=500_u64,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 8);
        prop_assert_eq!(guard.window(), window);

        // Future skew beyond max_future_skew -> NotYetValid.
        let future_issued = now.saturating_add(max_future_skew).saturating_add(extra);
        let future_ev = PresentedEvent {
            event_id: [1_u8; 32],
            payload_digest: [2_u8; 32],
            issued_at: future_issued,
        };
        let future_err = guard.admit(future_ev, now);
        prop_assert_eq!(
            future_err,
            Err(ReplayError::NotYetValid {
                issued_at: future_issued,
                now,
                max_future_skew,
            })
        );

        // Age beyond max_age -> Expired.
        let stale_issued = now.saturating_sub(max_age).saturating_sub(extra);
        let stale_ev = PresentedEvent {
            event_id: [3_u8; 32],
            payload_digest: [4_u8; 32],
            issued_at: stale_issued,
        };
        let expired_err = guard.admit(stale_ev, now);
        prop_assert_eq!(
            expired_err,
            Err(ReplayError::Expired {
                issued_at: stale_issued,
                now,
                max_age,
            })
        );

        // Clock regression below highest_now fails closed with ClockRegressed.
        let regressed_now = now.saturating_sub(1);
        let ok_ev = PresentedEvent {
            event_id: [5_u8; 32],
            payload_digest: [6_u8; 32],
            issued_at: regressed_now,
        };
        let reg_err = guard.admit(ok_ev, regressed_now);
        prop_assert_eq!(
            reg_err.clone(),
            Err(ReplayError::ClockRegressed {
                highest_now: now,
                now: regressed_now,
            })
        );
        if let Err(err) = reg_err {
            prop_assert!(err.is_capacity_or_clock_fault());
            prop_assert_eq!(err.as_str(), "clock_regressed");
        }
    }

    #[test]
    fn saturation_refuses_new_events_until_expiry_prunes_ledger(
        capacity in 1_usize..=6_usize,
        max_age in 5_u64..=500_u64,
        t0 in 100_u64..=10_000_u64,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew: 10,
        };
        let mut guard = ReplayGuard::new(window, capacity);
        prop_assert_eq!(guard.capacity(), capacity);

        for i in 0..capacity {
            let id_byte = u8::try_from(i.saturating_add(1)).unwrap_or(1);
            let ev = PresentedEvent {
                event_id: [id_byte; 32],
                payload_digest: [id_byte; 32],
                issued_at: t0,
            };
            prop_assert!(guard.admit(ev, t0).is_ok());
        }
        prop_assert!(guard.is_saturated());
        prop_assert_eq!(guard.remaining_capacity(), 0);

        let overflow_ev = PresentedEvent {
            event_id: [200_u8; 32],
            payload_digest: [200_u8; 32],
            issued_at: t0,
        };
        let sat_err = guard.admit(overflow_ev, t0);
        prop_assert_eq!(sat_err.clone(), Err(ReplayError::LedgerSaturated { capacity }));
        if let Err(err) = sat_err {
            prop_assert!(err.is_capacity_or_clock_fault());
        }

        // Advance clock past fresh_until(t0): old entries prune and fresh admission succeeds.
        let after_expiry = window.fresh_until(t0).saturating_add(1);
        let fresh_ev = PresentedEvent {
            event_id: [201_u8; 32],
            payload_digest: [201_u8; 32],
            issued_at: after_expiry,
        };
        prop_assert!(guard.admit(fresh_ev, after_expiry).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);
    }
}
