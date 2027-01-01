//! Property-based tests for `id_sync::federation::slices::b03_replay_guard` (Run 175 audit).
//!
//! Covers malformed zero-ID rejection before state mutation, freshness window
//! boundaries (`NotYetValid` / `Expired`), at-most-once admission with `Replay`
//! vs `BindingConflict` discrimination, post-expiry pruning without re-admission,
//! fail-closed `ClockRegressed`, and `LedgerSaturated` capacity bounds.
//!
//! Refs #10206, #9110, #4406.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn malformed_zero_event_id_rejected_before_clock_update(
        payload_digest in any::<[u8; 32]>(),
        issued_at in any::<u64>(),
        now in any::<u64>(),
        max_age in 0_u64..=10_000,
        max_future_skew in 0_u64..=10_000,
        capacity in 0_usize..=16,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, capacity);
        let event = PresentedEvent {
            event_id: [0_u8; 32],
            payload_digest,
            issued_at,
        };
        let err = guard.admit(event, now).unwrap_err();
        prop_assert_eq!(
            err.clone(),
            ReplayError::MalformedEnvelope {
                event_id: [0_u8; 32],
            }
        );
        prop_assert_eq!(err.as_str(), "malformed_envelope");
        prop_assert!(!err.is_capacity_or_clock_fault());
        prop_assert_eq!(guard.highest_now(), None);
        prop_assert_eq!(guard.ledger_len(), 0);
    }

    #[test]
    fn freshness_replay_binding_conflict_and_expiry_pruning(
        event_id in any::<[u8; 32]>(),
        payload_a in any::<[u8; 32]>(),
        payload_b in any::<[u8; 32]>(),
        issued_at in 100_u64..=100_000,
        max_age in 1_u64..=5_000,
        max_future_skew in 0_u64..=5_000,
    ) {
        prop_assume!(event_id != [0_u8; 32]);
        prop_assume!(payload_a != payload_b);

        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 8);
        prop_assert_eq!(guard.window(), window);

        let event = PresentedEvent {
            event_id,
            payload_digest: payload_a,
            issued_at,
        };

        // Too far in the future is rejected as NotYetValid.
        if issued_at > max_future_skew {
            let early_now = issued_at - max_future_skew - 1;
            let err = guard.admit(event, early_now).unwrap_err();
            prop_assert_eq!(
                err.clone(),
                ReplayError::NotYetValid {
                    issued_at,
                    now: early_now,
                    max_future_skew,
                }
            );
            prop_assert_eq!(err.as_str(), "not_yet_valid");
            prop_assert!(!err.is_capacity_or_clock_fault());
        }

        // First admission inside window succeeds.
        let accepted = guard.admit(event, issued_at).unwrap();
        prop_assert_eq!(accepted.event_id, event_id);
        prop_assert_eq!(accepted.payload_digest, payload_a);
        prop_assert_eq!(accepted.issued_at, issued_at);
        prop_assert_eq!(accepted.fresh_until, window.fresh_until(issued_at));
        prop_assert!(guard.contains(&event_id));
        prop_assert_eq!(guard.ledger_len(), 1);

        // Identical re-presentation is Replay.
        let rep = guard.admit(event, issued_at).unwrap_err();
        prop_assert_eq!(
            rep.clone(),
            ReplayError::Replay {
                event_id,
                first_seen_at: issued_at,
            }
        );
        prop_assert_eq!(rep.as_str(), "replay");

        // Reusing event_id with a different payload digest is BindingConflict.
        let conflicting = PresentedEvent {
            event_id,
            payload_digest: payload_b,
            issued_at,
        };
        let conflict = guard.admit(conflicting, issued_at).unwrap_err();
        prop_assert_eq!(
            conflict.clone(),
            ReplayError::BindingConflict {
                event_id,
                first_seen_at: issued_at,
            }
        );
        prop_assert_eq!(conflict.as_str(), "binding_conflict");

        // Advancing past fresh_until prunes the entry and rejects re-presentation as Expired.
        let expired_now = issued_at + max_age + 1;
        let exp = guard.admit(event, expired_now).unwrap_err();
        prop_assert_eq!(
            exp.clone(),
            ReplayError::Expired {
                issued_at,
                now: expired_now,
                max_age,
            }
        );
        prop_assert_eq!(exp.as_str(), "expired");
        prop_assert!(!guard.contains(&event_id));
        prop_assert_eq!(guard.ledger_len(), 0);
    }

    #[test]
    fn clock_regression_and_capacity_saturation_fail_closed(
        capacity in 1_usize..=8,
        base_now in 100_u64..=50_000,
        back_step in 1_u64..=100,
    ) {
        let window = FreshnessWindow {
            max_age: 1_000,
            max_future_skew: 100,
        };
        let mut guard = ReplayGuard::new(window, capacity);
        prop_assert_eq!(guard.capacity(), capacity);
        prop_assert_eq!(guard.remaining_capacity(), capacity);
        prop_assert!(!guard.is_saturated());

        for i in 0..capacity {
            let mut id = [0_u8; 32];
            id[0] = u8::try_from(i + 1).unwrap();
            let ev = PresentedEvent {
                event_id: id,
                payload_digest: [7_u8; 32],
                issued_at: base_now,
            };
            prop_assert!(guard.admit(ev, base_now).is_ok());
            prop_assert_eq!(guard.ledger_len(), i + 1);
            prop_assert_eq!(guard.remaining_capacity(), capacity - (i + 1));
        }

        prop_assert!(guard.is_saturated());

        // One more distinct event fails closed with LedgerSaturated.
        let overflow_ev = PresentedEvent {
            event_id: [0xff_u8; 32],
            payload_digest: [7_u8; 32],
            issued_at: base_now,
        };
        let sat = guard.admit(overflow_ev, base_now).unwrap_err();
        prop_assert_eq!(sat.clone(), ReplayError::LedgerSaturated { capacity });
        prop_assert_eq!(sat.as_str(), "ledger_saturated");
        prop_assert!(sat.is_capacity_or_clock_fault());

        // Clock regression fails closed with ClockRegressed without moving highest_now backwards.
        let regressed_now = base_now - back_step;
        let reg = guard.admit(overflow_ev, regressed_now).unwrap_err();
        prop_assert_eq!(
            reg.clone(),
            ReplayError::ClockRegressed {
                highest_now: base_now,
                now: regressed_now,
            }
        );
        prop_assert_eq!(reg.as_str(), "clock_regressed");
        prop_assert!(reg.is_capacity_or_clock_fault());
        prop_assert_eq!(guard.highest_now(), Some(base_now));
    }
}
