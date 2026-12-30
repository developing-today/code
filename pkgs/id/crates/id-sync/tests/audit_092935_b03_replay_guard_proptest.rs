//! Property-based tests for `id_sync::federation::slices::b03_replay_guard` (#10206).
//!
//! Covers freshness window saturation and inclusive/exclusive boundaries,
//! at-most-once replay and binding-conflict rejection, malformed zero-ID and
//! regressed-clock fail-closed behavior, and bounded ledger saturation/pruning.

use id_sync::federation::slices::b03_replay_guard::{
    Accepted, EventId, FreshnessWindow, LogicalTime, PayloadId, PresentedEvent, ReplayError,
    ReplayGuard,
};
use proptest::prelude::*;

fn nonzero_event_id() -> impl Strategy<Value = EventId> {
    any::<EventId>().prop_filter("event_id must be non-zero", |id| *id != [0u8; 32])
}

fn presented(
    event_id: EventId,
    payload_digest: PayloadId,
    issued_at: LogicalTime,
) -> PresentedEvent {
    PresentedEvent {
        event_id,
        payload_digest,
        issued_at,
    }
}

proptest! {
    #[test]
    fn fresh_until_saturates_and_matches_expiry_boundary(
        event_id in nonzero_event_id(),
        payload_digest in any::<PayloadId>(),
        issued_at in 0u64..=(u64::MAX - 10_000),
        max_age in 0u64..=5_000,
        max_future_skew in 0u64..=5_000,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let fresh_until = window.fresh_until(issued_at);
        prop_assert_eq!(fresh_until, issued_at.saturating_add(max_age));

        let mut guard_ok = ReplayGuard::new(window, 4);
        let accepted = guard_ok.admit(presented(event_id, payload_digest, issued_at), fresh_until);
        prop_assert_eq!(
            accepted,
            Ok(Accepted {
                event_id,
                payload_digest,
                issued_at,
                fresh_until,
            })
        );
        prop_assert!(guard_ok.contains(&event_id));
        prop_assert_eq!(guard_ok.ledger_len(), 1);
        prop_assert_eq!(guard_ok.highest_now(), Some(fresh_until));

        if let Some(after_expiry) = fresh_until.checked_add(1) {
            let mut guard_exp = ReplayGuard::new(window, 4);
            let err = guard_exp.admit(presented(event_id, payload_digest, issued_at), after_expiry);
            prop_assert_eq!(
                err,
                Err(ReplayError::Expired {
                    issued_at,
                    now: after_expiry,
                    max_age,
                })
            );
            prop_assert_eq!(guard_exp.ledger_len(), 0);
        }
    }

    #[test]
    fn fresh_until_saturates_at_u64_max(
        issued_at in (u64::MAX - 1_000)..=u64::MAX,
        max_age in 1_001u64..=10_000,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew: 0,
        };
        prop_assert_eq!(window.fresh_until(issued_at), u64::MAX);
    }

    #[test]
    fn future_skew_boundary_admits_at_limit_and_rejects_beyond(
        event_id in nonzero_event_id(),
        payload_digest in any::<PayloadId>(),
        now in 0u64..=(u64::MAX - 10_000),
        max_age in 0u64..=5_000,
        max_future_skew in 0u64..=5_000,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let at_limit = now.saturating_add(max_future_skew);
        let mut guard_ok = ReplayGuard::new(window, 4);
        let res = guard_ok.admit(presented(event_id, payload_digest, at_limit), now);
        prop_assert!(res.is_ok());

        if let Some(too_far) = at_limit.checked_add(1) {
            let mut guard_rej = ReplayGuard::new(window, 4);
            let err = guard_rej.admit(presented(event_id, payload_digest, too_far), now);
            prop_assert_eq!(
                err.as_ref(),
                Err(&ReplayError::NotYetValid {
                    issued_at: too_far,
                    now,
                    max_future_skew,
                })
            );
            if let Err(e) = err {
                prop_assert_eq!(e.as_str(), "not_yet_valid");
                prop_assert!(!e.is_capacity_or_clock_fault());
            }
            prop_assert_eq!(guard_rej.ledger_len(), 0);
        }
    }

    #[test]
    fn at_most_once_replay_binding_conflict_and_same_payload_distinct_id(
        event_id_a in nonzero_event_id(),
        event_id_b in nonzero_event_id(),
        payload_a in any::<PayloadId>(),
        payload_b in any::<PayloadId>(),
        issued_at in 100u64..=10_000,
        max_age in 50u64..=500,
        delta in 0u64..=50,
    ) {
        prop_assume!(event_id_a != event_id_b);
        prop_assume!(payload_a != payload_b);

        let window = FreshnessWindow {
            max_age,
            max_future_skew: 10,
        };
        let mut guard = ReplayGuard::new(window, 4);
        let now = issued_at + delta;

        prop_assert!(guard.admit(presented(event_id_a, payload_a, issued_at), now).is_ok());

        // Exact replay is rejected with Replay.
        let replay = guard.admit(presented(event_id_a, payload_a, issued_at), now);
        prop_assert_eq!(
            replay,
            Err(ReplayError::Replay {
                event_id: event_id_a,
                first_seen_at: issued_at,
            })
        );

        // Same event_id with changed payload_digest is a BindingConflict.
        let conflict = guard.admit(presented(event_id_a, payload_b, issued_at), now);
        prop_assert_eq!(
            conflict,
            Err(ReplayError::BindingConflict {
                event_id: event_id_a,
                first_seen_at: issued_at,
            })
        );

        // Distinct event_id carrying identical payload_digest is a new assertion and is accepted.
        let distinct = guard.admit(presented(event_id_b, payload_a, issued_at), now);
        prop_assert!(distinct.is_ok());
        prop_assert_eq!(guard.ledger_len(), 2);
    }

    #[test]
    fn malformed_zero_id_and_clock_regression_fail_closed(
        event_id in nonzero_event_id(),
        payload_digest in any::<PayloadId>(),
        t_high in 10u64..=100_000,
        back_step in 1u64..=10,
    ) {
        let window = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let mut guard = ReplayGuard::new(window, 4);

        // Zero event_id fails before touching clock or ledger.
        let malformed = guard.admit(presented([0u8; 32], payload_digest, t_high), t_high);
        prop_assert_eq!(
            malformed,
            Err(ReplayError::MalformedEnvelope {
                event_id: [0u8; 32],
            })
        );
        prop_assert_eq!(guard.highest_now(), None);
        prop_assert_eq!(guard.ledger_len(), 0);

        // Valid admission sets highest_now.
        prop_assert!(guard.admit(presented(event_id, payload_digest, t_high), t_high).is_ok());
        prop_assert_eq!(guard.highest_now(), Some(t_high));

        // Moving now backwards fails closed without mutating highest_now or ledger.
        let t_low = t_high - back_step;
        let regressed = guard.admit(presented(event_id, payload_digest, t_low), t_low);
        prop_assert_eq!(
            regressed.as_ref(),
            Err(&ReplayError::ClockRegressed {
                highest_now: t_high,
                now: t_low,
            })
        );
        if let Err(e) = regressed {
            prop_assert_eq!(e.as_str(), "clock_regressed");
            prop_assert!(e.is_capacity_or_clock_fault());
        }
        prop_assert_eq!(guard.highest_now(), Some(t_high));
        prop_assert_eq!(guard.ledger_len(), 1);
    }

    #[test]
    fn capacity_saturation_pruning_and_no_late_replay(
        capacity in 1usize..=8,
        issued_at in 100u64..=10_000,
        max_age in 1u64..=100,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew: 5,
        };
        let mut guard = ReplayGuard::new(window, capacity);
        prop_assert_eq!(guard.window(), window);
        prop_assert_eq!(guard.capacity(), capacity);
        prop_assert_eq!(guard.remaining_capacity(), capacity);
        prop_assert!(!guard.is_saturated());

        for idx in 1..=capacity {
            let mut id = [0u8; 32];
            id[0] = idx as u8;
            let res = guard.admit(presented(id, [idx as u8; 32], issued_at), issued_at);
            prop_assert!(res.is_ok());
        }
        prop_assert!(guard.is_saturated());
        prop_assert_eq!(guard.remaining_capacity(), 0);

        // One more distinct fresh event at the same logical time hits LedgerSaturated.
        let mut overflow_id = [0u8; 32];
        overflow_id[0] = (capacity + 1) as u8;
        let sat = guard.admit(presented(overflow_id, [99u8; 32], issued_at), issued_at);
        prop_assert_eq!(sat, Err(ReplayError::LedgerSaturated { capacity }));

        // Advancing past fresh_until prunes aged entries and admits fresh events,
        // while re-presenting an old event is rejected as Expired (never re-admitted).
        let later = window.fresh_until(issued_at) + 1;
        let old_id = {
            let mut id = [0u8; 32];
            id[0] = 1;
            id
        };
        let late_replay = guard.admit(presented(old_id, [1u8; 32], issued_at), later);
        prop_assert_eq!(
            late_replay,
            Err(ReplayError::Expired {
                issued_at,
                now: later,
                max_age,
            })
        );
        prop_assert_eq!(guard.ledger_len(), 0);
        prop_assert!(!guard.is_saturated());
        prop_assert!(guard.admit(presented(overflow_id, [99u8; 32], later), later).is_ok());
    }
}
