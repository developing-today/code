//! Property-based tests for `id_sync::federation::slices::b03_replay_guard` (Refs #10206).
//!
//! Covers saturating `FreshnessWindow::fresh_until`, null-ID rejection precedence,
//! first admission and counter accounting, replay vs. binding-conflict separation,
//! same-payload distinct-ID acceptance, freshness window boundaries, fail-closed
//! monotonic clock regression, ledger saturation and post-expiry pruning, and
//! `ReplayError` metadata/formatting.

use id_sync::federation::slices::b03_replay_guard::{
    Accepted, Binding, EventId, FreshnessWindow, LogicalTime, PayloadId, PresentedEvent,
    ReplayError, ReplayGuard,
};
use proptest::prelude::*;

fn arb_nonzero_id() -> impl Strategy<Value = EventId> {
    any::<EventId>().prop_filter("event_id must be non-zero", |id| *id != [0u8; 32])
}

proptest! {
    #[test]
    fn prop_fresh_until_saturates_without_overflow(
        issued_at in any::<LogicalTime>(),
        max_age in any::<LogicalTime>(),
        max_future_skew in any::<LogicalTime>(),
    ) {
        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let until = win.fresh_until(issued_at);
        prop_assert_eq!(until, issued_at.saturating_add(max_age));
        prop_assert!(until >= issued_at);
    }

    #[test]
    fn prop_malformed_zero_event_id_rejected_without_state_change(
        payload in any::<PayloadId>(),
        issued_at in any::<LogicalTime>(),
        now in any::<LogicalTime>(),
        capacity in 0usize..8usize,
    ) {
        let win = FreshnessWindow {
            max_age: 60,
            max_future_skew: 5,
        };
        let mut guard = ReplayGuard::new(win, capacity);
        let malformed = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest: payload,
            issued_at,
        };
        let res = guard.admit(malformed, now);
        prop_assert_eq!(
            res,
            Err(ReplayError::MalformedEnvelope {
                event_id: [0u8; 32],
            })
        );
        prop_assert_eq!(guard.ledger_len(), 0);
        prop_assert_eq!(guard.highest_now(), None);
        prop_assert_eq!(guard.remaining_capacity(), capacity);
    }

    #[test]
    fn prop_valid_first_admission_updates_counters_and_binding(
        event_id in arb_nonzero_id(),
        payload_digest in any::<PayloadId>(),
        issued_at in 1_000u64..100_000u64,
        age_delta in 0u64..=60u64,
        capacity in 1usize..16usize,
    ) {
        let win = FreshnessWindow {
            max_age: 60,
            max_future_skew: 5,
        };
        let mut guard = ReplayGuard::new(win, capacity);
        prop_assert_eq!(guard.window(), win);
        prop_assert_eq!(guard.capacity(), capacity);
        prop_assert_eq!(guard.remaining_capacity(), capacity);
        prop_assert!(!guard.is_saturated());
        prop_assert!(!guard.contains(&event_id));

        let evt = PresentedEvent {
            event_id,
            payload_digest,
            issued_at,
        };
        prop_assert_eq!(
            evt.binding(),
            Binding {
                payload_digest,
                issued_at,
            }
        );

        let now = issued_at.saturating_add(age_delta);
        let accepted = guard.admit(evt, now);
        prop_assert_eq!(
            accepted,
            Ok(Accepted {
                event_id,
                payload_digest,
                issued_at,
                fresh_until: win.fresh_until(issued_at),
            })
        );
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert_eq!(guard.remaining_capacity(), capacity - 1);
        prop_assert_eq!(guard.is_saturated(), capacity == 1);
        prop_assert_eq!(guard.highest_now(), Some(now));
        prop_assert!(guard.contains(&event_id));
    }

    #[test]
    fn prop_replay_rejected_while_distinct_id_same_payload_accepted(
        id1 in arb_nonzero_id(),
        id2 in arb_nonzero_id(),
        payload in any::<PayloadId>(),
        issued_at in 1_000u64..50_000u64,
        step in 0u64..=30u64,
    ) {
        prop_assume!(id1 != id2);
        let win = FreshnessWindow {
            max_age: 60,
            max_future_skew: 5,
        };
        let mut guard = ReplayGuard::new(win, 4);
        let e1 = PresentedEvent {
            event_id: id1,
            payload_digest: payload,
            issued_at,
        };
        prop_assert!(guard.admit(e1, issued_at).is_ok());

        let now2 = issued_at.saturating_add(step);
        let rep = guard.admit(e1, now2);
        prop_assert_eq!(
            rep,
            Err(ReplayError::Replay {
                event_id: id1,
                first_seen_at: issued_at,
            })
        );
        prop_assert_eq!(guard.ledger_len(), 1);

        // Distinct event ID with identical payload digest is a new assertion.
        let e2 = PresentedEvent {
            event_id: id2,
            payload_digest: payload,
            issued_at: now2,
        };
        prop_assert!(guard.admit(e2, now2).is_ok());
        prop_assert_eq!(guard.ledger_len(), 2);
        prop_assert!(guard.contains(&id2));
    }

    #[test]
    fn prop_reused_id_with_changed_binding_is_conflict(
        event_id in arb_nonzero_id(),
        p1 in any::<PayloadId>(),
        p2 in any::<PayloadId>(),
        issued_at in 1_000u64..50_000u64,
    ) {
        prop_assume!(p1 != p2);
        let win = FreshnessWindow {
            max_age: 60,
            max_future_skew: 5,
        };
        let mut guard = ReplayGuard::new(win, 4);
        let e1 = PresentedEvent {
            event_id,
            payload_digest: p1,
            issued_at,
        };
        prop_assert!(guard.admit(e1, issued_at).is_ok());

        let conflict_payload = PresentedEvent {
            event_id,
            payload_digest: p2,
            issued_at,
        };
        prop_assert_eq!(
            guard.admit(conflict_payload, issued_at),
            Err(ReplayError::BindingConflict {
                event_id,
                first_seen_at: issued_at,
            })
        );

        let conflict_time = PresentedEvent {
            event_id,
            payload_digest: p1,
            issued_at: issued_at + 1,
        };
        prop_assert_eq!(
            guard.admit(conflict_time, issued_at + 1),
            Err(ReplayError::BindingConflict {
                event_id,
                first_seen_at: issued_at,
            })
        );
        prop_assert_eq!(guard.ledger_len(), 1);
    }

    #[test]
    fn prop_freshness_window_boundaries_inclusive(
        id_early in arb_nonzero_id(),
        id_late in arb_nonzero_id(),
        id_ok_future in arb_nonzero_id(),
        id_ok_age in arb_nonzero_id(),
        payload in any::<PayloadId>(),
        now in 10_000u64..100_000u64,
        max_age in 1u64..500u64,
        max_future_skew in 0u64..100u64,
    ) {
        prop_assume!(id_ok_future != id_ok_age);
        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(win, 8);

        let too_future = PresentedEvent {
            event_id: id_early,
            payload_digest: payload,
            issued_at: now + max_future_skew + 1,
        };
        prop_assert_eq!(
            guard.admit(too_future, now),
            Err(ReplayError::NotYetValid {
                issued_at: now + max_future_skew + 1,
                now,
                max_future_skew,
            })
        );

        let too_old = PresentedEvent {
            event_id: id_late,
            payload_digest: payload,
            issued_at: now - max_age - 1,
        };
        prop_assert_eq!(
            guard.admit(too_old, now),
            Err(ReplayError::Expired {
                issued_at: now - max_age - 1,
                now,
                max_age,
            })
        );
        prop_assert_eq!(guard.ledger_len(), 0);

        // Exact inclusive bounds are accepted.
        let exact_future = PresentedEvent {
            event_id: id_ok_future,
            payload_digest: payload,
            issued_at: now + max_future_skew,
        };
        prop_assert!(guard.admit(exact_future, now).is_ok());

        let exact_age = PresentedEvent {
            event_id: id_ok_age,
            payload_digest: payload,
            issued_at: now - max_age,
        };
        prop_assert!(guard.admit(exact_age, now).is_ok());
        prop_assert_eq!(guard.ledger_len(), 2);
    }

    #[test]
    fn prop_clock_regression_fails_closed(
        id1 in arb_nonzero_id(),
        id2 in arb_nonzero_id(),
        payload in any::<PayloadId>(),
        now1 in 1_000u64..50_000u64,
        regress_by in 1u64..500u64,
    ) {
        let win = FreshnessWindow {
            max_age: 60,
            max_future_skew: 5,
        };
        let mut guard = ReplayGuard::new(win, 4);
        let e1 = PresentedEvent {
            event_id: id1,
            payload_digest: payload,
            issued_at: now1,
        };
        prop_assert!(guard.admit(e1, now1).is_ok());

        let now2 = now1 - regress_by;
        let e2 = PresentedEvent {
            event_id: id2,
            payload_digest: payload,
            issued_at: now2,
        };
        prop_assert_eq!(
            guard.admit(e2, now2),
            Err(ReplayError::ClockRegressed {
                highest_now: now1,
                now: now2,
            })
        );
        prop_assert_eq!(guard.highest_now(), Some(now1));
        prop_assert_eq!(guard.ledger_len(), 1);
    }

    #[test]
    fn prop_saturation_and_post_expiry_pruning_prevent_re_admission(
        id1 in arb_nonzero_id(),
        id2 in arb_nonzero_id(),
        id3 in arb_nonzero_id(),
        payload in any::<PayloadId>(),
        t0 in 1_000u64..50_000u64,
        max_age in 1u64..200u64,
    ) {
        prop_assume!(id1 != id2 && id1 != id3 && id2 != id3);
        let win = FreshnessWindow {
            max_age,
            max_future_skew: 5,
        };
        let mut guard = ReplayGuard::new(win, 2);

        let e1 = PresentedEvent {
            event_id: id1,
            payload_digest: payload,
            issued_at: t0,
        };
        let e2 = PresentedEvent {
            event_id: id2,
            payload_digest: payload,
            issued_at: t0,
        };
        let e3 = PresentedEvent {
            event_id: id3,
            payload_digest: payload,
            issued_at: t0,
        };
        prop_assert!(guard.admit(e1, t0).is_ok());
        prop_assert!(guard.admit(e2, t0).is_ok());
        prop_assert!(guard.is_saturated());
        prop_assert_eq!(guard.remaining_capacity(), 0);

        prop_assert_eq!(
            guard.admit(e3, t0),
            Err(ReplayError::LedgerSaturated { capacity: 2 })
        );

        // Advance past expiry: e1 and e2 prune out, freeing slots for a new event.
        let t_after = t0 + max_age + 1;
        let e3_fresh = PresentedEvent {
            event_id: id3,
            payload_digest: payload,
            issued_at: t_after,
        };
        prop_assert!(guard.admit(e3_fresh, t_after).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert!(!guard.contains(&id1));
        prop_assert!(guard.contains(&id3));

        // Re-presenting pruned e1 fails as Expired, never re-admitted.
        prop_assert_eq!(
            guard.admit(e1, t_after),
            Err(ReplayError::Expired {
                issued_at: t0,
                now: t_after,
                max_age,
            })
        );
    }

    #[test]
    fn prop_zero_capacity_guard_is_always_saturated(
        event_id in arb_nonzero_id(),
        payload in any::<PayloadId>(),
        now in 100u64..10_000u64,
    ) {
        let win = FreshnessWindow {
            max_age: 60,
            max_future_skew: 5,
        };
        let mut guard = ReplayGuard::new(win, 0);
        prop_assert!(guard.is_saturated());
        prop_assert_eq!(guard.remaining_capacity(), 0);

        let evt = PresentedEvent {
            event_id,
            payload_digest: payload,
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(evt, now),
            Err(ReplayError::LedgerSaturated { capacity: 0 })
        );
        prop_assert_eq!(guard.ledger_len(), 0);
    }

    #[test]
    fn prop_replay_error_labels_and_display_cover_all_variants(
        event_id in arb_nonzero_id(),
        t1 in 0u64..10_000u64,
        t2 in 0u64..10_000u64,
        cap in 0usize..100usize,
    ) {
        let cases: [(ReplayError, &str, bool); 7] = [
            (
                ReplayError::MalformedEnvelope { event_id: [0u8; 32] },
                "malformed_envelope",
                false,
            ),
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

        for (err, expected_label, expected_fault) in &cases {
            prop_assert_eq!(err.as_str(), *expected_label);
            prop_assert_eq!(err.is_capacity_or_clock_fault(), *expected_fault);
            let rendered = format!("{err}");
            prop_assert!(!rendered.is_empty());
        }
    }
}
