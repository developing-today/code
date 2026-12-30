//! Property-based tests for federation slice B03 (`b03_replay_guard`).
//!
//! Covers null event-ID rejection, monotonic clock fail-closed behavior,
//! freshness window boundaries (including `u64::MAX` saturation), at-most-once
//! admission (`Replay` vs `BindingConflict`), distinct-ID shared payloads, and
//! capacity fail-closed saturation plus pruning recovery.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b03_replay_guard.rs"]
mod b03_replay_guard;

use b03_replay_guard::{
    Accepted, FreshnessWindow, LogicalTime, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

fn non_zero_id() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>().prop_filter("event_id must be non-zero", |id| *id != [0u8; 32])
}

proptest! {
    #[test]
    fn null_event_id_is_always_malformed(
        payload_digest in any::<[u8; 32]>(),
        issued_at in any::<LogicalTime>(),
        now in any::<LogicalTime>(),
        max_age in 0u64..10_000,
        max_future_skew in 0u64..10_000,
    ) {
        let mut guard = ReplayGuard::new(
            FreshnessWindow {
                max_age,
                max_future_skew,
            },
            16,
        );
        let event = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest,
            issued_at,
        };
        prop_assert_eq!(
            guard.admit(event, now),
            Err(ReplayError::MalformedEnvelope { event_id: [0u8; 32] })
        );
        prop_assert_eq!(guard.ledger_len(), 0);
    }

    #[test]
    fn freshness_boundaries_and_saturation_hold(
        event_id in non_zero_id(),
        payload_digest in any::<[u8; 32]>(),
        now in 1_000u64..1_000_000,
        max_age in 0u64..500,
        max_future_skew in 0u64..500,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        prop_assert_eq!(window.fresh_until(u64::MAX), u64::MAX);

        // Exactly past future skew -> NotYetValid.
        let mut future_guard = ReplayGuard::new(window, 4);
        let future_issued = now.saturating_add(max_future_skew).saturating_add(1);
        prop_assert_eq!(
            future_guard.admit(
                PresentedEvent {
                    event_id,
                    payload_digest,
                    issued_at: future_issued,
                },
                now,
            ),
            Err(ReplayError::NotYetValid {
                issued_at: future_issued,
                now,
                max_future_skew,
            })
        );

        // Exactly past max_age -> Expired.
        let mut expired_guard = ReplayGuard::new(window, 4);
        let old_issued = now.saturating_sub(max_age).saturating_sub(1);
        prop_assert_eq!(
            expired_guard.admit(
                PresentedEvent {
                    event_id,
                    payload_digest,
                    issued_at: old_issued,
                },
                now,
            ),
            Err(ReplayError::Expired {
                issued_at: old_issued,
                now,
                max_age,
            })
        );

        // Exactly at inclusive boundary -> Accepted.
        let mut ok_guard = ReplayGuard::new(window, 4);
        let edge_issued = now.saturating_sub(max_age);
        prop_assert_eq!(
            ok_guard.admit(
                PresentedEvent {
                    event_id,
                    payload_digest,
                    issued_at: edge_issued,
                },
                now,
            ),
            Ok(Accepted {
                event_id,
                payload_digest,
                issued_at: edge_issued,
                fresh_until: window.fresh_until(edge_issued),
            })
        );
    }

    #[test]
    fn replay_conflict_distinct_id_and_clock_regression_invariants(
        id_a in non_zero_id(),
        id_b in non_zero_id(),
        payload_a in any::<[u8; 32]>(),
        payload_b in any::<[u8; 32]>(),
        t0 in 100u64..100_000,
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(payload_a != payload_b);

        let window = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let mut guard = ReplayGuard::new(window, 8);
        prop_assert_eq!(guard.window(), window);

        let ev_a = PresentedEvent {
            event_id: id_a,
            payload_digest: payload_a,
            issued_at: t0,
        };
        prop_assert!(guard.admit(ev_a, t0).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);

        // Same ID + same binding -> Replay.
        prop_assert_eq!(
            guard.admit(ev_a, t0.saturating_add(1)),
            Err(ReplayError::Replay {
                event_id: id_a,
                first_seen_at: t0,
            })
        );

        // Same ID + changed payload -> BindingConflict.
        let ev_conflict = PresentedEvent {
            event_id: id_a,
            payload_digest: payload_b,
            issued_at: t0,
        };
        prop_assert_eq!(
            guard.admit(ev_conflict, t0.saturating_add(2)),
            Err(ReplayError::BindingConflict {
                event_id: id_a,
                first_seen_at: t0,
            })
        );

        // Different ID + identical payload -> Accepted as new assertion.
        let ev_b = PresentedEvent {
            event_id: id_b,
            payload_digest: payload_a,
            issued_at: t0.saturating_add(2),
        };
        prop_assert!(guard.admit(ev_b, t0.saturating_add(2)).is_ok());
        prop_assert_eq!(guard.ledger_len(), 2);

        // Regressed logical clock -> ClockRegressed (fail-closed).
        prop_assert_eq!(
            guard.admit(ev_b, t0.saturating_add(1)),
            Err(ReplayError::ClockRegressed {
                highest_now: t0.saturating_add(2),
                now: t0.saturating_add(1),
            })
        );
    }

    #[test]
    fn ledger_saturation_fails_closed_until_entries_prune(
        capacity in 1usize..=6,
        t0 in 100u64..50_000,
    ) {
        let window = FreshnessWindow {
            max_age: 30,
            max_future_skew: 5,
        };
        let mut guard = ReplayGuard::new(window, capacity);

        for i in 1..=(capacity as u8) {
            let ev = PresentedEvent {
                event_id: [i; 32],
                payload_digest: [i; 32],
                issued_at: t0,
            };
            prop_assert!(guard.admit(ev, t0).is_ok());
        }
        prop_assert_eq!(guard.ledger_len(), capacity);

        // At capacity while all entries remain fresh -> LedgerSaturated.
        let extra = PresentedEvent {
            event_id: [0xFE; 32],
            payload_digest: [0xFE; 32],
            issued_at: t0,
        };
        prop_assert_eq!(
            guard.admit(extra, t0.saturating_add(1)),
            Err(ReplayError::LedgerSaturated { capacity })
        );

        // Once clock advances past fresh_until, old entries prune and fresh event succeeds.
        let after_expiry = t0.saturating_add(window.max_age).saturating_add(1);
        let fresh_after = PresentedEvent {
            event_id: [0xFF; 32],
            payload_digest: [0xFF; 32],
            issued_at: after_expiry,
        };
        prop_assert!(guard.admit(fresh_after, after_expiry).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);
    }
}
