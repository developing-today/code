//! Property-based tests for `id_sync::federation::slices::b03_replay_guard`
//! (slice B03, Refs #10206, Refs #9110).
//!
//! Covers freshness-window saturation and monotonicity, malformed null-ID
//! rejection precedence, clock-regression fail-closed invariance, replay vs.
//! binding-conflict discrimination, ledger saturation and expiry pruning, and
//! observability label/fault classification invariants.

use id_sync::federation::slices::b03_replay_guard::{
    EventId, FreshnessWindow, PayloadId, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

fn non_null_event_id() -> impl Strategy<Value = EventId> {
    any::<[u8; 32]>().prop_filter("event_id must be non-null", |id| *id != [0u8; 32])
}

fn payload_id() -> impl Strategy<Value = PayloadId> {
    any::<[u8; 32]>()
}

proptest! {
    #[test]
    fn freshness_window_fresh_until_is_saturating_and_monotonic(
        max_age in any::<u64>(),
        max_future_skew in any::<u64>(),
        t1 in any::<u64>(),
        t2 in any::<u64>(),
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let (lo, hi) = if t1 <= t2 { (t1, t2) } else { (t2, t1) };
        let f_lo = window.fresh_until(lo);
        let f_hi = window.fresh_until(hi);

        prop_assert_eq!(f_lo, lo.saturating_add(max_age));
        prop_assert_eq!(f_hi, hi.saturating_add(max_age));
        prop_assert!(f_lo >= lo);
        prop_assert!(f_hi >= hi);
        prop_assert!(f_lo <= f_hi);
    }

    #[test]
    fn null_event_id_fails_closed_before_clock_or_capacity_checks(
        max_age in 0u64..10_000,
        max_future_skew in 0u64..10_000,
        capacity in 0usize..8,
        payload_digest in payload_id(),
        issued_at in any::<u64>(),
        now in any::<u64>(),
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, capacity);
        let null_event = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest,
            issued_at,
        };
        let res = guard.admit(&null_event, now);
        let Err(err) = res else {
            return Err(TestCaseError::fail("null event_id must be rejected"));
        };
        prop_assert_eq!(
            err,
            ReplayError::MalformedEnvelope {
                event_id: [0u8; 32]
            }
        );
        prop_assert_eq!(err.as_str(), "malformed_envelope");
        prop_assert!(!err.is_capacity_or_clock_fault());
        prop_assert_eq!(guard.ledger_len(), 0);
        prop_assert_eq!(guard.highest_now(), None);
    }

    #[test]
    fn clock_regression_fails_closed_without_mutating_guard(
        event_id1 in non_null_event_id(),
        event_id2 in non_null_event_id(),
        payload1 in payload_id(),
        payload2 in payload_id(),
        now1 in 1u64..1_000_000,
        delta in 1u64..10_000,
    ) {
        let now0 = now1.saturating_sub(delta);
        prop_assume!(now0 < now1);

        let window = FreshnessWindow {
            max_age: 1_000,
            max_future_skew: 1_000,
        };
        let mut guard = ReplayGuard::new(window, 16);
        let first = PresentedEvent {
            event_id: event_id1,
            payload_digest: payload1,
            issued_at: now1,
        };
        let admitted = guard
            .admit(&first, now1)
            .map_err(|e| TestCaseError::fail(format!("first admit should succeed: {e}")))?;
        prop_assert_eq!(admitted.event_id, event_id1);
        prop_assert_eq!(guard.highest_now(), Some(now1));

        let second = PresentedEvent {
            event_id: event_id2,
            payload_digest: payload2,
            issued_at: now0,
        };
        let Err(err) = guard.admit(&second, now0) else {
            return Err(TestCaseError::fail("clock regression must be rejected"));
        };
        prop_assert_eq!(
            err,
            ReplayError::ClockRegressed {
                highest_now: now1,
                now: now0
            }
        );
        prop_assert_eq!(err.as_str(), "clock_regressed");
        prop_assert!(err.is_capacity_or_clock_fault());
        prop_assert_eq!(guard.highest_now(), Some(now1));
        prop_assert_eq!(guard.ledger_len(), 1);
    }

    #[test]
    fn freshness_window_boundaries_classify_future_expired_and_valid(
        event_id in non_null_event_id(),
        payload_digest in payload_id(),
        max_age in 0u64..5_000,
        max_future_skew in 0u64..5_000,
        now in 0u64..50_000,
        issued_at in 0u64..50_000,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 8);
        let event = PresentedEvent {
            event_id,
            payload_digest,
            issued_at,
        };

        let result = guard.admit(&event, now);
        if issued_at > now.saturating_add(max_future_skew) {
            prop_assert_eq!(
                result,
                Err(ReplayError::NotYetValid {
                    issued_at,
                    now,
                    max_future_skew,
                })
            );
            prop_assert_eq!(guard.ledger_len(), 0);
        } else if now > issued_at.saturating_add(max_age) {
            prop_assert_eq!(
                result,
                Err(ReplayError::Expired {
                    issued_at,
                    now,
                    max_age,
                })
            );
            prop_assert_eq!(guard.ledger_len(), 0);
        } else {
            let accepted = result
                .map_err(|e| TestCaseError::fail(format!("in-window event should admit: {e}")))?;
            prop_assert_eq!(accepted.event_id, event_id);
            prop_assert_eq!(accepted.payload_digest, payload_digest);
            prop_assert_eq!(accepted.issued_at, issued_at);
            prop_assert_eq!(accepted.fresh_until, window.fresh_until(issued_at));
            prop_assert!(guard.contains(&event_id));
            prop_assert_eq!(guard.ledger_len(), 1);
        }
    }

    #[test]
    fn duplicate_event_id_distinguishes_replay_from_binding_conflict(
        event_id in non_null_event_id(),
        payload1 in payload_id(),
        payload2 in payload_id(),
        now1 in 100u64..10_000,
        advance in 0u64..500,
        issued_shift in 0u64..10,
    ) {
        let window = FreshnessWindow {
            max_age: 2_000,
            max_future_skew: 500,
        };
        let mut guard = ReplayGuard::new(window, 16);
        let first = PresentedEvent {
            event_id,
            payload_digest: payload1,
            issued_at: now1,
        };
        let _ = guard
            .admit(&first, now1)
            .map_err(|e| TestCaseError::fail(format!("initial admit failed: {e}")))?;

        let now2 = now1.saturating_add(advance);
        let replay = guard.admit(&first, now2);
        prop_assert_eq!(
            replay,
            Err(ReplayError::Replay {
                event_id,
                first_seen_at: now1,
            })
        );

        let alt_issued = now1.saturating_add(issued_shift);
        let different_binding = payload2 != payload1 || alt_issued != now1;
        prop_assume!(different_binding);

        let conflicting = PresentedEvent {
            event_id,
            payload_digest: payload2,
            issued_at: alt_issued,
        };
        prop_assert_ne!(conflicting.binding(), first.binding());

        let conflict_res = guard.admit(&conflicting, now2);
        prop_assert_eq!(
            conflict_res,
            Err(ReplayError::BindingConflict {
                event_id,
                first_seen_at: now1,
            })
        );
        prop_assert_eq!(guard.ledger_len(), 1);
    }

    #[test]
    fn capacity_saturation_recovers_after_expiry_pruning(
        capacity in 1usize..=8,
        max_age in 1u64..1_000,
        base_now in 100u64..10_000,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew: 100,
        };
        let mut guard = ReplayGuard::new(window, capacity);
        prop_assert_eq!(guard.window(), window);
        prop_assert_eq!(guard.capacity(), capacity);
        prop_assert_eq!(guard.remaining_capacity(), capacity);
        prop_assert!(!guard.is_saturated());

        for idx in 0..capacity {
            let mut id = [0u8; 32];
            id[0] = (idx as u8).saturating_add(1);
            id[31] = 0xA5;
            let ev = PresentedEvent {
                event_id: id,
                payload_digest: [idx as u8; 32],
                issued_at: base_now,
            };
            let _ = guard
                .admit(&ev, base_now)
                .map_err(|e| TestCaseError::fail(format!("fill admit {idx} failed: {e}")))?;
        }

        prop_assert_eq!(guard.ledger_len(), capacity);
        prop_assert_eq!(guard.remaining_capacity(), 0);
        prop_assert!(guard.is_saturated());

        let overflow_event = PresentedEvent {
            event_id: [0xFE; 32],
            payload_digest: [0x11; 32],
            issued_at: base_now,
        };
        let Err(sat_err) = guard.admit(&overflow_event, base_now) else {
            return Err(TestCaseError::fail("saturated guard must reject new event"));
        };
        prop_assert_eq!(sat_err, ReplayError::LedgerSaturated { capacity });
        prop_assert_eq!(sat_err.as_str(), "ledger_saturated");
        prop_assert!(sat_err.is_capacity_or_clock_fault());

        let after_expiry = base_now.saturating_add(max_age).saturating_add(1);
        let fresh_after = PresentedEvent {
            event_id: [0xFD; 32],
            payload_digest: [0x22; 32],
            issued_at: after_expiry,
        };
        let admitted = guard
            .admit(&fresh_after, after_expiry)
            .map_err(|e| TestCaseError::fail(format!("post-expiry admit failed: {e}")))?;
        prop_assert_eq!(admitted.event_id, [0xFD; 32]);
        prop_assert_eq!(guard.ledger_len(), 1);
    }

    #[test]
    fn zero_capacity_guard_is_always_saturated(
        event_id in non_null_event_id(),
        payload_digest in payload_id(),
        now in 0u64..100_000,
    ) {
        let window = FreshnessWindow {
            max_age: 1_000,
            max_future_skew: 1_000,
        };
        let mut guard = ReplayGuard::new(window, 0);
        prop_assert!(guard.is_saturated());
        prop_assert_eq!(guard.remaining_capacity(), 0);

        let ev = PresentedEvent {
            event_id,
            payload_digest,
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(&ev, now),
            Err(ReplayError::LedgerSaturated { capacity: 0 })
        );
    }

    #[test]
    fn replay_error_display_and_fault_classification_invariants(
        event_id in any::<[u8; 32]>(),
        a in any::<u64>(),
        b in any::<u64>(),
        c in any::<u64>(),
        cap in any::<usize>(),
    ) {
        let variants = [
            (
                ReplayError::MalformedEnvelope { event_id },
                "malformed_envelope",
                false,
            ),
            (
                ReplayError::NotYetValid {
                    issued_at: a,
                    now: b,
                    max_future_skew: c,
                },
                "not_yet_valid",
                false,
            ),
            (
                ReplayError::Expired {
                    issued_at: a,
                    now: b,
                    max_age: c,
                },
                "expired",
                false,
            ),
            (
                ReplayError::Replay {
                    event_id,
                    first_seen_at: a,
                },
                "replay",
                false,
            ),
            (
                ReplayError::BindingConflict {
                    event_id,
                    first_seen_at: a,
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
                    highest_now: a,
                    now: b,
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
