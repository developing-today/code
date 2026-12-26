//! Property-based audit tests for `id_sync::federation::slices::b03_replay_guard`
//! (slice B03, Refs #10206, #4406, #25105).
//!
//! Producer-authored static audit suite covering:
//! - At-most-once admission, exact `Replay` rejection, and distinct-ID / same-payload acceptance.
//! - `BindingConflict` on reused `event_id` with altered `payload_digest` or `issued_at`.
//! - Inclusive freshness window boundaries (`max_age`, `max_future_skew`) and `u64::MAX` saturation.
//! - Fail-closed `ClockRegressed` guard preserving `highest_now` and live ledger state.
//! - Fail-closed `LedgerSaturated` capacity enforcement, expiry-driven pruning, and late-replay
//!   rejection as `Expired` rather than re-admission.
//! - Structural null `event_id` rejection (`MalformedEnvelope`) and `ReplayError` label/Display checks.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::federation::slices::b03_replay_guard::{
    EventId, FreshnessWindow, PayloadId, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

fn non_zero_id() -> impl Strategy<Value = EventId> {
    any::<EventId>().prop_filter("non-zero event_id", |id| *id != [0u8; 32])
}

proptest! {
    #[test]
    fn prop_first_admission_succeeds_and_exact_replay_rejected(
        id1 in non_zero_id(),
        id2 in non_zero_id(),
        payload in any::<PayloadId>(),
        issued_at in 100u64..=1_000_000,
        max_age in 1u64..=10_000,
        max_future_skew in 0u64..=1_000,
        offset in 0u64..=10_000,
    ) {
        prop_assume!(id1 != id2);
        let now = issued_at.saturating_add(offset.min(max_age));
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 16);
        prop_assert_eq!(guard.window(), window);
        prop_assert_eq!(guard.capacity(), 16);
        prop_assert_eq!(guard.remaining_capacity(), 16);
        prop_assert_eq!(guard.highest_now(), None);

        let ev1 = PresentedEvent {
            event_id: id1,
            payload_digest: payload,
            issued_at,
        };
        let accepted = guard.admit(ev1, now).unwrap();
        prop_assert_eq!(accepted.event_id, id1);
        prop_assert_eq!(accepted.payload_digest, payload);
        prop_assert_eq!(accepted.issued_at, issued_at);
        prop_assert_eq!(accepted.fresh_until, window.fresh_until(issued_at));
        prop_assert!(guard.contains(&id1));
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert_eq!(guard.remaining_capacity(), 15);
        prop_assert_eq!(guard.highest_now(), Some(now));

        // Exact re-presentation is Replay, never a second admission.
        prop_assert_eq!(
            guard.admit(ev1, now),
            Err(ReplayError::Replay {
                event_id: id1,
                first_seen_at: issued_at,
            })
        );
        prop_assert_eq!(guard.ledger_len(), 1);

        // Distinct event_id with identical payload digest is a distinct assertion and is admitted.
        let ev2 = PresentedEvent {
            event_id: id2,
            payload_digest: payload,
            issued_at,
        };
        let accepted2 = guard.admit(ev2, now).unwrap();
        prop_assert_eq!(accepted2.event_id, id2);
        prop_assert_eq!(guard.ledger_len(), 2);
    }

    #[test]
    fn prop_binding_conflict_on_reused_id_with_altered_payload_or_time(
        id in non_zero_id(),
        payload1 in any::<PayloadId>(),
        payload2 in any::<PayloadId>(),
        issued_at in 1_000u64..=100_000,
    ) {
        prop_assume!(payload1 != payload2);
        let window = FreshnessWindow {
            max_age: 100,
            max_future_skew: 20,
        };
        let mut guard = ReplayGuard::new(window, 8);
        let ev = PresentedEvent {
            event_id: id,
            payload_digest: payload1,
            issued_at,
        };
        guard.admit(ev, issued_at).unwrap();

        // Altered payload digest -> BindingConflict.
        let altered_payload = PresentedEvent {
            event_id: id,
            payload_digest: payload2,
            issued_at,
        };
        prop_assert_eq!(
            guard.admit(altered_payload, issued_at),
            Err(ReplayError::BindingConflict {
                event_id: id,
                first_seen_at: issued_at,
            })
        );

        // Altered issued_at (still fresh) -> BindingConflict.
        let altered_time = PresentedEvent {
            event_id: id,
            payload_digest: payload1,
            issued_at: issued_at + 1,
        };
        prop_assert_eq!(
            guard.admit(altered_time, issued_at + 1),
            Err(ReplayError::BindingConflict {
                event_id: id,
                first_seen_at: issued_at,
            })
        );
        prop_assert_eq!(guard.ledger_len(), 1);
    }

    #[test]
    fn prop_freshness_window_boundaries_and_overflow_safety(
        id_ok_future in non_zero_id(),
        id_bad_future in non_zero_id(),
        id_ok_age in non_zero_id(),
        id_bad_age in non_zero_id(),
        payload in any::<PayloadId>(),
        now in 1_000u64..=500_000,
        max_age in 1u64..=500,
        max_future_skew in 0u64..=500,
    ) {
        prop_assume!(
            id_ok_future != id_bad_future
                && id_ok_future != id_ok_age
                && id_ok_future != id_bad_age
                && id_bad_future != id_ok_age
                && id_bad_future != id_bad_age
                && id_ok_age != id_bad_age
        );
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 16);

        // Exactly at now + max_future_skew is admitted.
        let ok_future = PresentedEvent {
            event_id: id_ok_future,
            payload_digest: payload,
            issued_at: now + max_future_skew,
        };
        prop_assert!(guard.admit(ok_future, now).is_ok());

        // One second past future skew is NotYetValid.
        let bad_future = PresentedEvent {
            event_id: id_bad_future,
            payload_digest: payload,
            issued_at: now + max_future_skew + 1,
        };
        prop_assert_eq!(
            guard.admit(bad_future, now),
            Err(ReplayError::NotYetValid {
                issued_at: now + max_future_skew + 1,
                now,
                max_future_skew,
            })
        );

        // Exactly at now - max_age is admitted.
        let ok_age = PresentedEvent {
            event_id: id_ok_age,
            payload_digest: payload,
            issued_at: now - max_age,
        };
        prop_assert!(guard.admit(ok_age, now).is_ok());

        // One second older than max_age is Expired.
        let bad_age = PresentedEvent {
            event_id: id_bad_age,
            payload_digest: payload,
            issued_at: now - max_age - 1,
        };
        prop_assert_eq!(
            guard.admit(bad_age, now),
            Err(ReplayError::Expired {
                issued_at: now - max_age - 1,
                now,
                max_age,
            })
        );

        // u64::MAX saturation check.
        prop_assert_eq!(window.fresh_until(u64::MAX), u64::MAX);
    }

    #[test]
    fn prop_clock_regression_fails_closed_without_mutating_ledger(
        id1 in non_zero_id(),
        id2 in non_zero_id(),
        payload in any::<PayloadId>(),
        t_high in 100u64..=100_000,
        delta in 1u64..=99,
    ) {
        prop_assume!(id1 != id2);
        let mut guard = ReplayGuard::new(
            FreshnessWindow {
                max_age: 1_000,
                max_future_skew: 100,
            },
            8,
        );
        let ev1 = PresentedEvent {
            event_id: id1,
            payload_digest: payload,
            issued_at: t_high,
        };
        guard.admit(ev1, t_high).unwrap();

        let t_low = t_high - delta;
        let ev2 = PresentedEvent {
            event_id: id2,
            payload_digest: payload,
            issued_at: t_low,
        };
        let err = guard.admit(ev2, t_low).unwrap_err();
        prop_assert_eq!(
            err,
            ReplayError::ClockRegressed {
                highest_now: t_high,
                now: t_low,
            }
        );
        prop_assert!(err.is_capacity_or_clock_fault());
        prop_assert_eq!(guard.highest_now(), Some(t_high));
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert!(!guard.contains(&id2));
    }

    #[test]
    fn prop_capacity_saturation_refuses_eviction_until_expiry_prunes(
        cap in 1usize..=8,
        max_age in 5u64..=100,
        t0 in 100u64..=10_000,
    ) {
        let mut guard = ReplayGuard::new(
            FreshnessWindow {
                max_age,
                max_future_skew: 10,
            },
            cap,
        );

        for i in 1..=cap {
            let mut id = [0u8; 32];
            id[0] = u8::try_from(i).unwrap();
            let ev = PresentedEvent {
                event_id: id,
                payload_digest: [0xAA; 32],
                issued_at: t0,
            };
            guard.admit(ev, t0).unwrap();
        }
        prop_assert!(guard.is_saturated());
        prop_assert_eq!(guard.remaining_capacity(), 0);

        // Next distinct event while saturated is refused without evicting live entries.
        let extra = PresentedEvent {
            event_id: [0xFF; 32],
            payload_digest: [0xBB; 32],
            issued_at: t0,
        };
        let err = guard.admit(extra, t0).unwrap_err();
        prop_assert_eq!(err, ReplayError::LedgerSaturated { capacity: cap });
        prop_assert!(err.is_capacity_or_clock_fault());
        prop_assert_eq!(guard.ledger_len(), cap);

        // Advancing past t0 + max_age prunes expired entries and admits a fresh event.
        let t_after = t0 + max_age + 1;
        let fresh_after = PresentedEvent {
            event_id: [0xEE; 32],
            payload_digest: [0xCC; 32],
            issued_at: t_after,
        };
        guard.admit(fresh_after, t_after).unwrap();
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert!(guard.contains(&[0xEE; 32]));

        // Re-presenting a pruned old event at t_after is still rejected as Expired.
        let mut old_id = [0u8; 32];
        old_id[0] = 1;
        let old_ev = PresentedEvent {
            event_id: old_id,
            payload_digest: [0xAA; 32],
            issued_at: t0,
        };
        prop_assert_eq!(
            guard.admit(old_ev, t_after),
            Err(ReplayError::Expired {
                issued_at: t0,
                now: t_after,
                max_age,
            })
        );
    }

    #[test]
    fn prop_null_event_id_always_malformed(
        payload in any::<PayloadId>(),
        issued_at in any::<u64>(),
        now in any::<u64>(),
    ) {
        let mut guard = ReplayGuard::new(
            FreshnessWindow {
                max_age: 10,
                max_future_skew: 10,
            },
            0,
        );
        let ev = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest: payload,
            issued_at,
        };
        let err = guard.admit(ev, now).unwrap_err();
        prop_assert_eq!(err, ReplayError::MalformedEnvelope { event_id: [0u8; 32] });
        prop_assert_eq!(err.as_str(), "malformed_envelope");
        prop_assert!(!err.is_capacity_or_clock_fault());
        prop_assert!(!err.to_string().is_empty());
        prop_assert_eq!(guard.highest_now(), None);
    }
}
