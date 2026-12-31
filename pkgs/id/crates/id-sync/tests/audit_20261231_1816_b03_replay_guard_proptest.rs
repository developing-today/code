//! Property-based audit tests for `id_sync::federation::slices::b03_replay_guard`
//! (Crate Audit 1A `id-sync`, Run `20261231-1816`; `Refs #4406`, `Refs #25105`).
//!
//! Covers freshness window boundaries and saturation, all-zero event ID
//! rejection, at-most-once admission with `Replay` vs `BindingConflict`
//! discrimination, capacity saturation and post-expiry pruning recovery,
//! fail-closed monotonic clock enforcement, and `ReplayError` classification.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::federation::slices::b03_replay_guard::{
    Accepted, FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

fn nonzero_id() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>().prop_filter("non-zero event_id", |id| *id != [0u8; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn freshness_window_bounds_and_null_event_rejection(
        id_past in nonzero_id(),
        id_future in nonzero_id(),
        payload in any::<[u8; 32]>(),
        max_age in 1u64..10_000,
        max_future_skew in 0u64..1_000,
        now in 20_000u64..100_000,
    ) {
        prop_assume!(id_past != id_future);

        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        prop_assert_eq!(window.fresh_until(u64::MAX), u64::MAX);

        let mut guard = ReplayGuard::new(window, 8);
        prop_assert_eq!(guard.window(), window);
        prop_assert_eq!(guard.highest_now(), None);

        // All-zero event_id fails closed as MalformedEnvelope without advancing highest_now.
        let null_evt = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest: payload,
            issued_at: now,
        };
        let err_null = guard.admit(null_evt, now).unwrap_err();
        prop_assert_eq!(&err_null, &ReplayError::MalformedEnvelope { event_id: [0u8; 32] });
        prop_assert_eq!(err_null.as_str(), "malformed_envelope");
        prop_assert!(!err_null.is_capacity_or_clock_fault());
        prop_assert_eq!(guard.highest_now(), None);
        prop_assert_eq!(guard.ledger_len(), 0);

        // Strictly past max_future_skew is NotYetValid.
        let too_future = PresentedEvent {
            event_id: id_future,
            payload_digest: payload,
            issued_at: now + max_future_skew + 1,
        };
        let err_future = guard.admit(too_future, now).unwrap_err();
        prop_assert_eq!(
            &err_future,
            &ReplayError::NotYetValid {
                issued_at: now + max_future_skew + 1,
                now,
                max_future_skew,
            }
        );
        prop_assert_eq!(err_future.as_str(), "not_yet_valid");

        // Exact upper skew boundary is accepted (inclusive).
        let at_skew = PresentedEvent {
            event_id: id_future,
            payload_digest: payload,
            issued_at: now + max_future_skew,
        };
        let acc_future = guard.admit(at_skew, now).unwrap();
        prop_assert_eq!(acc_future.fresh_until, (now + max_future_skew).saturating_add(max_age));

        // Strictly older than max_age is Expired.
        let too_old = PresentedEvent {
            event_id: id_past,
            payload_digest: payload,
            issued_at: now - max_age - 1,
        };
        let err_old = guard.admit(too_old, now).unwrap_err();
        prop_assert_eq!(
            &err_old,
            &ReplayError::Expired {
                issued_at: now - max_age - 1,
                now,
                max_age,
            }
        );
        prop_assert_eq!(err_old.as_str(), "expired");

        // Exact max_age boundary is accepted (inclusive).
        let at_age = PresentedEvent {
            event_id: id_past,
            payload_digest: payload,
            issued_at: now - max_age,
        };
        let acc_past = guard.admit(at_age, now).unwrap();
        prop_assert_eq!(acc_past.fresh_until, now);
    }

    #[test]
    fn at_most_once_replay_binding_conflict_and_distinct_id_same_payload(
        id_a in nonzero_id(),
        id_b in nonzero_id(),
        payload_1 in any::<[u8; 32]>(),
        payload_2 in any::<[u8; 32]>(),
        max_age in 10u64..1_000,
        now in 2_000u64..50_000,
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(payload_1 != payload_2);

        let window = FreshnessWindow {
            max_age,
            max_future_skew: 10,
        };
        let mut guard = ReplayGuard::new(window, 4);

        let evt_a = PresentedEvent {
            event_id: id_a,
            payload_digest: payload_1,
            issued_at: now,
        };
        let accepted = guard.admit(evt_a, now).unwrap();
        prop_assert_eq!(
            accepted,
            Accepted {
                event_id: id_a,
                payload_digest: payload_1,
                issued_at: now,
                fresh_until: now.saturating_add(max_age),
            }
        );
        prop_assert!(guard.contains(&id_a));
        prop_assert_eq!(guard.ledger_len(), 1);

        // Identical re-presentation yields Replay.
        let err_replay = guard.admit(evt_a, now).unwrap_err();
        prop_assert_eq!(
            &err_replay,
            &ReplayError::Replay {
                event_id: id_a,
                first_seen_at: now,
            }
        );
        prop_assert_eq!(err_replay.as_str(), "replay");
        prop_assert!(!err_replay.is_capacity_or_clock_fault());

        // Same event_id with altered payload_digest yields BindingConflict.
        let conflicting = PresentedEvent {
            event_id: id_a,
            payload_digest: payload_2,
            issued_at: now,
        };
        let err_conflict = guard.admit(conflicting, now).unwrap_err();
        prop_assert_eq!(
            &err_conflict,
            &ReplayError::BindingConflict {
                event_id: id_a,
                first_seen_at: now,
            }
        );
        prop_assert_eq!(err_conflict.as_str(), "binding_conflict");

        // Distinct event_id carrying the identical payload_digest is a new assertion.
        let evt_b = PresentedEvent {
            event_id: id_b,
            payload_digest: payload_1,
            issued_at: now,
        };
        prop_assert!(guard.admit(evt_b, now).is_ok());
        prop_assert_eq!(guard.ledger_len(), 2);
        prop_assert!(guard.contains(&id_b));
    }

    #[test]
    fn capacity_saturation_and_expiry_pruning_never_reopen_replay(
        id_1 in nonzero_id(),
        id_2 in nonzero_id(),
        id_3 in nonzero_id(),
        payload in any::<[u8; 32]>(),
        max_age in 5u64..500,
        now in 1_000u64..50_000,
    ) {
        prop_assume!(id_1 != id_2 && id_2 != id_3 && id_1 != id_3);

        let window = FreshnessWindow {
            max_age,
            max_future_skew: 5,
        };
        let mut guard = ReplayGuard::new(window, 2);
        prop_assert_eq!(guard.capacity(), 2);
        prop_assert_eq!(guard.remaining_capacity(), 2);
        prop_assert!(!guard.is_saturated());

        let e1 = PresentedEvent {
            event_id: id_1,
            payload_digest: payload,
            issued_at: now,
        };
        let e2 = PresentedEvent {
            event_id: id_2,
            payload_digest: payload,
            issued_at: now,
        };
        let e3 = PresentedEvent {
            event_id: id_3,
            payload_digest: payload,
            issued_at: now,
        };

        prop_assert!(guard.admit(e1, now).is_ok());
        prop_assert_eq!(guard.remaining_capacity(), 1);
        prop_assert!(guard.admit(e2, now).is_ok());
        prop_assert_eq!(guard.remaining_capacity(), 0);
        prop_assert!(guard.is_saturated());

        // Saturated guard refuses new events rather than evicting live entries.
        let err_sat = guard.admit(e3, now).unwrap_err();
        prop_assert_eq!(&err_sat, &ReplayError::LedgerSaturated { capacity: 2 });
        prop_assert_eq!(err_sat.as_str(), "ledger_saturated");
        prop_assert!(err_sat.is_capacity_or_clock_fault());
        prop_assert!(guard.contains(&id_1));
        prop_assert!(guard.contains(&id_2));

        // Advancing past fresh_until prunes aged entries, freeing capacity for fresh events,
        // while late re-presentation of e1 is rejected as Expired (never re-admitted).
        let after_expiry = now + max_age + 1;
        let err_late = guard.admit(e1, after_expiry).unwrap_err();
        let late_is_expired = matches!(err_late, ReplayError::Expired { .. });
        prop_assert!(late_is_expired);
        prop_assert_eq!(guard.ledger_len(), 0);
        prop_assert!(!guard.is_saturated());

        let fresh_e3 = PresentedEvent {
            event_id: id_3,
            payload_digest: payload,
            issued_at: after_expiry,
        };
        prop_assert!(guard.admit(fresh_e3, after_expiry).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert!(guard.contains(&id_3));
    }

    #[test]
    fn clock_regression_fails_closed_without_mutating_state(
        id_1 in nonzero_id(),
        id_2 in nonzero_id(),
        payload in any::<[u8; 32]>(),
        now in 100u64..100_000,
        back_step in 1u64..100,
    ) {
        prop_assume!(id_1 != id_2);

        let window = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let mut guard = ReplayGuard::new(window, 4);

        let e1 = PresentedEvent {
            event_id: id_1,
            payload_digest: payload,
            issued_at: now,
        };
        prop_assert!(guard.admit(e1, now).is_ok());
        prop_assert_eq!(guard.highest_now(), Some(now));

        let regressed = now - back_step;
        let e2 = PresentedEvent {
            event_id: id_2,
            payload_digest: payload,
            issued_at: regressed,
        };
        let err = guard.admit(e2, regressed).unwrap_err();
        prop_assert_eq!(
            &err,
            &ReplayError::ClockRegressed {
                highest_now: now,
                now: regressed,
            }
        );
        prop_assert_eq!(err.as_str(), "clock_regressed");
        prop_assert!(err.is_capacity_or_clock_fault());

        // Guard state must be unchanged after regressed-clock rejection.
        prop_assert_eq!(guard.highest_now(), Some(now));
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert!(guard.contains(&id_1));
        prop_assert!(!guard.contains(&id_2));
    }

    #[test]
    fn replay_error_display_and_classification_are_consistent(
        event_id in any::<[u8; 32]>(),
        t1 in any::<u64>(),
        t2 in any::<u64>(),
        cap in 0usize..1_024,
    ) {
        let variants = [
            (ReplayError::MalformedEnvelope { event_id }, "malformed_envelope", false),
            (
                ReplayError::NotYetValid {
                    issued_at: t1,
                    now: t2,
                    max_future_skew: 5,
                },
                "not_yet_valid",
                false,
            ),
            (
                ReplayError::Expired {
                    issued_at: t1,
                    now: t2,
                    max_age: 60,
                },
                "expired",
                false,
            ),
            (
                ReplayError::Replay {
                    event_id,
                    first_seen_at: t1,
                },
                "replay",
                false,
            ),
            (
                ReplayError::BindingConflict {
                    event_id,
                    first_seen_at: t1,
                },
                "binding_conflict",
                false,
            ),
            (
                ReplayError::LedgerSaturated { capacity: cap },
                "ledger_saturated",
                true,
            ),
            (
                ReplayError::ClockRegressed {
                    highest_now: t1,
                    now: t2,
                },
                "clock_regressed",
                true,
            ),
        ];

        for (err, expected_label, expected_fault) in variants {
            prop_assert_eq!(err.as_str(), expected_label);
            prop_assert_eq!(err.is_capacity_or_clock_fault(), expected_fault);
            prop_assert!(!err.to_string().is_empty());
        }
    }
}
