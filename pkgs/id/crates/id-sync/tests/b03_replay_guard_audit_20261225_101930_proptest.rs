#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_sync::federation::slices::b03_replay_guard`.
//!
//! Covers null-ID fail-closed rejection, saturating freshness-window boundary
//! arithmetic (`u64::MAX`), at-most-once replay and binding-conflict detection,
//! monotonic clock regression rejection, and fail-closed capacity saturation
//! with expiry pruning.
//!
//! Refs #4406, #20785.

use id_sync::federation::slices::b03_replay_guard::{
    EventId, FreshnessWindow, LogicalTime, PayloadId, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

fn arb_nonzero_id() -> impl Strategy<Value = EventId> {
    any::<EventId>().prop_filter("event_id must be non-zero", |id| *id != [0u8; 32])
}

fn arb_time() -> impl Strategy<Value = LogicalTime> {
    prop_oneof![
        Just(0u64),
        Just(1u64),
        Just(u64::MAX - 1),
        Just(u64::MAX),
        any::<u64>(),
    ]
}

fn arb_window() -> impl Strategy<Value = FreshnessWindow> {
    (arb_time(), arb_time()).prop_map(|(max_age, max_future_skew)| FreshnessWindow {
        max_age,
        max_future_skew,
    })
}

proptest! {
    #[test]
    fn prop_null_event_id_fails_closed_without_mutating_guard(
        window in arb_window(),
        capacity in 0usize..=16,
        payload_digest in any::<PayloadId>(),
        issued_at in arb_time(),
        now in arb_time(),
    ) {
        let mut guard = ReplayGuard::new(window, capacity);
        let null_event = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest,
            issued_at,
        };
        let err = guard.admit(null_event, now).unwrap_err();
        prop_assert_eq!(err.clone(), ReplayError::MalformedEnvelope { event_id: [0u8; 32] });
        prop_assert_eq!(err.as_str(), "malformed_envelope");
        prop_assert!(!err.is_capacity_or_clock_fault());
        prop_assert!(!err.to_string().is_empty());
        prop_assert_eq!(guard.highest_now(), None);
        prop_assert_eq!(guard.ledger_len(), 0);
        prop_assert_eq!(guard.capacity(), capacity);
        prop_assert_eq!(guard.remaining_capacity(), capacity);
        prop_assert_eq!(guard.window(), window);
    }

    #[test]
    fn prop_freshness_window_saturation_and_inclusive_bounds(
        event_id in arb_nonzero_id(),
        payload_digest in any::<PayloadId>(),
        issued_at in 0u64..=10_000_000,
        max_age in 0u64..=1_000_000,
        max_future_skew in 0u64..=1_000_000,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        prop_assert_eq!(window.fresh_until(issued_at), issued_at.saturating_add(max_age));
        prop_assert_eq!(window.fresh_until(u64::MAX), u64::MAX);

        let evt = PresentedEvent {
            event_id,
            payload_digest,
            issued_at,
        };

        // Inclusive upper age bound: now == issued_at + max_age is admitted.
        let mut g_upper = ReplayGuard::new(window, 4);
        let upper_now = issued_at.saturating_add(max_age);
        let accepted = g_upper.admit(evt, upper_now).unwrap();
        prop_assert_eq!(accepted.event_id, event_id);
        prop_assert_eq!(accepted.payload_digest, payload_digest);
        prop_assert_eq!(accepted.issued_at, issued_at);
        prop_assert_eq!(accepted.fresh_until, upper_now);

        // One tick past fresh_until is Expired.
        if let Some(expired_now) = upper_now.checked_add(1) {
            let mut g_exp = ReplayGuard::new(window, 4);
            let err = g_exp.admit(evt, expired_now).unwrap_err();
            prop_assert_eq!(
                err.clone(),
                ReplayError::Expired {
                    issued_at,
                    now: expired_now,
                    max_age,
                }
            );
            prop_assert_eq!(err.as_str(), "expired");
            prop_assert!(!err.is_capacity_or_clock_fault());
        }

        // Inclusive future-skew bound: issued_at == now + max_future_skew is admitted.
        if let Some(min_valid_now) = issued_at.checked_sub(max_future_skew) {
            let mut g_skew = ReplayGuard::new(window, 4);
            prop_assert!(g_skew.admit(evt, min_valid_now).is_ok());

            if let Some(too_early_now) = min_valid_now.checked_sub(1) {
                let mut g_early = ReplayGuard::new(window, 4);
                let err = g_early.admit(evt, too_early_now).unwrap_err();
                prop_assert_eq!(
                    err.clone(),
                    ReplayError::NotYetValid {
                        issued_at,
                        now: too_early_now,
                        max_future_skew,
                    }
                );
                prop_assert_eq!(err.as_str(), "not_yet_valid");
                prop_assert!(!err.is_capacity_or_clock_fault());
            }
        }
    }

    #[test]
    fn prop_at_most_once_replay_binding_conflict_and_distinct_event_id(
        id_a in arb_nonzero_id(),
        id_b in arb_nonzero_id(),
        payload_a in any::<PayloadId>(),
        payload_b in any::<PayloadId>(),
        issued_at in 100u64..=10_000,
        max_age in 10u64..=5_000,
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(payload_a != payload_b);

        let window = FreshnessWindow {
            max_age,
            max_future_skew: 50,
        };
        let mut guard = ReplayGuard::new(window, 8);
        let evt_a = PresentedEvent {
            event_id: id_a,
            payload_digest: payload_a,
            issued_at,
        };

        prop_assert!(guard.admit(evt_a, issued_at).is_ok());
        prop_assert!(guard.contains(&id_a));
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert_eq!(guard.highest_now(), Some(issued_at));

        // Exact re-presentation yields Replay.
        let replay_err = guard.admit(evt_a, issued_at).unwrap_err();
        prop_assert_eq!(
            replay_err.clone(),
            ReplayError::Replay {
                event_id: id_a,
                first_seen_at: issued_at,
            }
        );
        prop_assert_eq!(replay_err.as_str(), "replay");
        prop_assert!(!replay_err.is_capacity_or_clock_fault());

        // Same event_id with altered payload_digest yields BindingConflict.
        let conflict_evt = PresentedEvent {
            event_id: id_a,
            payload_digest: payload_b,
            issued_at,
        };
        let conflict_err = guard.admit(conflict_evt, issued_at).unwrap_err();
        prop_assert_eq!(
            conflict_err.clone(),
            ReplayError::BindingConflict {
                event_id: id_a,
                first_seen_at: issued_at,
            }
        );
        prop_assert_eq!(conflict_err.as_str(), "binding_conflict");
        prop_assert!(!conflict_err.is_capacity_or_clock_fault());

        // Different event_id carrying identical payload_digest is admitted as new.
        let same_payload_new_id = PresentedEvent {
            event_id: id_b,
            payload_digest: payload_a,
            issued_at,
        };
        prop_assert!(guard.admit(same_payload_new_id, issued_at).is_ok());
        prop_assert!(guard.contains(&id_b));
        prop_assert_eq!(guard.ledger_len(), 2);
    }

    #[test]
    fn prop_clock_regression_fails_closed_without_mutation(
        event_id in arb_nonzero_id(),
        payload_digest in any::<PayloadId>(),
        high_now in 1u64..=1_000_000,
        delta in 1u64..=10_000,
    ) {
        let low_now = high_now.saturating_sub(delta);
        prop_assume!(low_now < high_now);

        let window = FreshnessWindow {
            max_age: 1_000,
            max_future_skew: 100,
        };
        let mut guard = ReplayGuard::new(window, 4);
        let first = PresentedEvent {
            event_id,
            payload_digest,
            issued_at: high_now,
        };
        prop_assert!(guard.admit(first, high_now).is_ok());

        let before_len = guard.ledger_len();
        let err = guard.admit(first, low_now).unwrap_err();
        prop_assert_eq!(
            err.clone(),
            ReplayError::ClockRegressed {
                highest_now: high_now,
                now: low_now,
            }
        );
        prop_assert_eq!(err.as_str(), "clock_regressed");
        prop_assert!(err.is_capacity_or_clock_fault());
        prop_assert_eq!(guard.highest_now(), Some(high_now));
        prop_assert_eq!(guard.ledger_len(), before_len);
    }

    #[test]
    fn prop_capacity_saturation_and_expiry_pruning_never_reopen_replay(
        capacity in 1usize..=8,
        base_time in 100u64..=100_000,
        max_age in 1u64..=1_000,
        payload_digest in any::<PayloadId>(),
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew: 10,
        };
        let mut guard = ReplayGuard::new(window, capacity);

        // Fill ledger to exact capacity with distinct non-zero event IDs.
        for idx in 0..capacity {
            let mut id = [0u8; 32];
            id[0] = u8::try_from(idx + 1).unwrap();
            let evt = PresentedEvent {
                event_id: id,
                payload_digest,
                issued_at: base_time,
            };
            prop_assert!(guard.admit(evt, base_time).is_ok());
        }
        prop_assert!(guard.is_saturated());
        prop_assert_eq!(guard.remaining_capacity(), 0);

        // Next fresh distinct event is refused with LedgerSaturated.
        let mut overflow_id = [0u8; 32];
        overflow_id[0] = 0xFE;
        let overflow_evt = PresentedEvent {
            event_id: overflow_id,
            payload_digest,
            issued_at: base_time,
        };
        let sat_err = guard.admit(overflow_evt, base_time).unwrap_err();
        prop_assert_eq!(sat_err.clone(), ReplayError::LedgerSaturated { capacity });
        prop_assert_eq!(sat_err.as_str(), "ledger_saturated");
        prop_assert!(sat_err.is_capacity_or_clock_fault());

        // Advance clock past base_time + max_age: old entries prune, fresh event succeeds.
        let later = base_time + max_age + 1;
        let fresh_evt = PresentedEvent {
            event_id: overflow_id,
            payload_digest,
            issued_at: later,
        };
        prop_assert!(guard.admit(fresh_evt, later).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert!(guard.contains(&overflow_id));

        // Re-presenting a pruned initial event at `later` is rejected as Expired.
        let mut first_id = [0u8; 32];
        first_id[0] = 1;
        let stale_first = PresentedEvent {
            event_id: first_id,
            payload_digest,
            issued_at: base_time,
        };
        let exp_err = guard.admit(stale_first, later).unwrap_err();
        prop_assert_eq!(
            exp_err,
            ReplayError::Expired {
                issued_at: base_time,
                now: later,
                max_age,
            }
        );
    }
}
