//! Property-based tests for `federation::slices::b03_replay_guard` (B03, #10206).
//!
//! Covers structural validation and freshness window boundaries, replay and
//! binding-conflict discrimination with fail-closed clock regression, and
//! finite-capacity saturation with expiry-only pruning.

use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn freshness_boundaries_and_structural_precedence(
        max_age in 0u64..=10_000,
        max_future_skew in 0u64..=5_000,
        now in 0u64..=20_000,
        issued_at in 0u64..=30_000,
        id_byte in 1u8..=255,
        payload_byte in any::<u8>(),
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        prop_assert_eq!(window.fresh_until(issued_at), issued_at.saturating_add(max_age));

        let mut guard = ReplayGuard::new(window, 4);

        // Null event_id is always rejected structurally without advancing highest_now.
        let malformed = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest: [payload_byte; 32],
            issued_at,
        };
        prop_assert_eq!(
            guard.admit(malformed, now),
            Err(ReplayError::MalformedEnvelope { event_id: [0u8; 32] })
        );
        prop_assert_eq!(guard.highest_now(), None);
        prop_assert_eq!(guard.ledger_len(), 0);

        let event = PresentedEvent {
            event_id: [id_byte; 32],
            payload_digest: [payload_byte; 32],
            issued_at,
        };
        let res = guard.admit(event, now);
        prop_assert_eq!(guard.highest_now(), Some(now));

        if issued_at > now.saturating_add(max_future_skew) {
            prop_assert_eq!(
                res,
                Err(ReplayError::NotYetValid {
                    issued_at,
                    now,
                    max_future_skew,
                })
            );
            prop_assert!(!guard.contains(&event.event_id));
        } else if now > window.fresh_until(issued_at) {
            prop_assert_eq!(
                res,
                Err(ReplayError::Expired {
                    issued_at,
                    now,
                    max_age,
                })
            );
            prop_assert!(!guard.contains(&event.event_id));
        } else {
            let accepted = match res {
                Ok(a) => a,
                Err(e) => {
                    prop_assert!(false, "expected Accepted, got {:?}", e);
                    return Ok(());
                }
            };
            prop_assert_eq!(accepted.event_id, event.event_id);
            prop_assert_eq!(accepted.payload_digest, event.payload_digest);
            prop_assert_eq!(accepted.issued_at, issued_at);
            prop_assert_eq!(accepted.fresh_until, window.fresh_until(issued_at));
            prop_assert!(guard.contains(&event.event_id));
            prop_assert_eq!(guard.ledger_len(), 1);
        }
    }

    #[test]
    fn replay_binding_conflict_and_clock_regression_invariants(
        id_a in 1u8..=120,
        id_b in 121u8..=250,
        payload_a in 0u8..=127,
        payload_b in 128u8..=255,
        now in 50u64..=10_000,
        regress_delta in 1u64..=50,
    ) {
        let window = FreshnessWindow {
            max_age: 500,
            max_future_skew: 10,
        };
        let mut guard = ReplayGuard::new(window, 4);

        let evt_a = PresentedEvent {
            event_id: [id_a; 32],
            payload_digest: [payload_a; 32],
            issued_at: now,
        };
        prop_assert!(guard.admit(evt_a, now).is_ok());

        // Exact re-presentation is Replay.
        let replay_err = guard.admit(evt_a, now);
        prop_assert_eq!(
            replay_err,
            Err(ReplayError::Replay {
                event_id: evt_a.event_id,
                first_seen_at: now,
            })
        );

        // Same event_id with changed payload digest is BindingConflict.
        let conflict = PresentedEvent {
            event_id: evt_a.event_id,
            payload_digest: [payload_b; 32],
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(conflict, now),
            Err(ReplayError::BindingConflict {
                event_id: evt_a.event_id,
                first_seen_at: now,
            })
        );

        // Distinct event_id carrying the identical payload digest is accepted as new.
        let distinct_same_payload = PresentedEvent {
            event_id: [id_b; 32],
            payload_digest: [payload_a; 32],
            issued_at: now,
        };
        prop_assert!(guard.admit(distinct_same_payload, now).is_ok());
        prop_assert_eq!(guard.ledger_len(), 2);

        // Regressed clock fails closed without lowering highest_now.
        let earlier = now - regress_delta;
        let regressed = guard.admit(
            PresentedEvent {
                event_id: [255u8; 32],
                payload_digest: [0u8; 32],
                issued_at: earlier,
            },
            earlier,
        );
        match regressed {
            Err(err) => {
                prop_assert_eq!(
                    err,
                    ReplayError::ClockRegressed {
                        highest_now: now,
                        now: earlier,
                    }
                );
                prop_assert!(err.is_capacity_or_clock_fault());
            }
            Ok(acc) => {
                prop_assert!(false, "expected ClockRegressed, got {:?}", acc);
                return Ok(());
            }
        }
        prop_assert_eq!(guard.highest_now(), Some(now));
    }

    #[test]
    fn capacity_saturation_and_expiry_pruning_invariants(
        cap in 1usize..=6,
        max_age in 1u64..=1_000,
        t0 in 0u64..=10_000,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew: 0,
        };
        let mut guard = ReplayGuard::new(window, cap);
        prop_assert_eq!(guard.capacity(), cap);
        prop_assert_eq!(guard.remaining_capacity(), cap);
        prop_assert!(!guard.is_saturated());

        for idx in 0..cap {
            let evt = PresentedEvent {
                event_id: [(idx as u8) + 1; 32],
                payload_digest: [idx as u8; 32],
                issued_at: t0,
            };
            prop_assert!(guard.admit(evt, t0).is_ok());
        }
        prop_assert_eq!(guard.ledger_len(), cap);
        prop_assert_eq!(guard.remaining_capacity(), 0);
        prop_assert!(guard.is_saturated());

        // One more live event at t0 fails closed with LedgerSaturated.
        let overflow = PresentedEvent {
            event_id: [200u8; 32],
            payload_digest: [200u8; 32],
            issued_at: t0,
        };
        match guard.admit(overflow, t0) {
            Err(err) => {
                prop_assert_eq!(err, ReplayError::LedgerSaturated { capacity: cap });
                prop_assert!(err.is_capacity_or_clock_fault());
            }
            Ok(acc) => {
                prop_assert!(false, "expected LedgerSaturated, got {:?}", acc);
                return Ok(());
            }
        }
        prop_assert_eq!(guard.ledger_len(), cap);

        // Advancing past t0 + max_age prunes aged-out entries and accepts new ones.
        let t1 = t0.saturating_add(max_age).saturating_add(1);
        let fresh_after = PresentedEvent {
            event_id: [201u8; 32],
            payload_digest: [201u8; 32],
            issued_at: t1,
        };
        prop_assert!(guard.admit(fresh_after, t1).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert!(guard.contains(&fresh_after.event_id));

        // Re-presenting a pruned t0 event at t1 is rejected as Expired, never re-admitted.
        let late_replay = PresentedEvent {
            event_id: [1u8; 32],
            payload_digest: [0u8; 32],
            issued_at: t0,
        };
        prop_assert_eq!(
            guard.admit(late_replay, t1),
            Err(ReplayError::Expired {
                issued_at: t0,
                now: t1,
                max_age,
            })
        );
    }
}
