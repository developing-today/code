//! Property-based tests for `id_sync::federation::slices::b03_replay_guard` (Refs #10206).
//!
//! Covers `FreshnessWindow::fresh_until` saturation, fail-closed rejection of null event IDs and
//! regressed clocks, freshness/replay/binding-conflict precedence, and fail-closed capacity
//! saturation with expiry pruning recovery.

use id_sync::federation::slices::b03_replay_guard::{
    Accepted, FreshnessWindow, LogicalTime, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

fn bytes32_strategy() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn non_zero_event_id_strategy() -> impl Strategy<Value = [u8; 32]> {
    bytes32_strategy().prop_filter("non-zero event_id", |id| *id != [0u8; 32])
}

proptest! {
    #[test]
    fn freshness_window_fresh_until_saturates_monotonically(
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
    fn guard_rejects_null_event_id_and_regressed_clock_fail_closed(
        valid_id in non_zero_event_id_strategy(),
        other_id in non_zero_event_id_strategy(),
        payload in bytes32_strategy(),
        now in 1_000u64..100_000u64,
        regress_delta in 1u64..500u64,
        max_age in 1u64..5_000u64,
        max_future_skew in 0u64..500u64,
    ) {
        prop_assume!(valid_id != other_id);

        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(win, 4);
        prop_assert_eq!(guard.window(), win);
        prop_assert_eq!(guard.capacity(), 4);
        prop_assert_eq!(guard.highest_now(), None);

        let null_evt = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest: payload,
            issued_at: now,
        };
        let null_res = guard.admit(null_evt, now);
        prop_assert_eq!(
            &null_res,
            &Err(ReplayError::MalformedEnvelope { event_id: [0u8; 32] })
        );
        if let Err(err) = null_res {
            prop_assert_eq!(err.as_str(), "malformed_envelope");
            prop_assert!(!err.is_capacity_or_clock_fault());
        }
        prop_assert_eq!(guard.highest_now(), None);
        prop_assert_eq!(guard.ledger_len(), 0);

        let valid_evt = PresentedEvent {
            event_id: valid_id,
            payload_digest: payload,
            issued_at: now,
        };
        prop_assert!(guard.admit(valid_evt, now).is_ok());
        prop_assert_eq!(guard.highest_now(), Some(now));

        let regressed_now = now - regress_delta;
        let regressed_evt = PresentedEvent {
            event_id: other_id,
            payload_digest: payload,
            issued_at: regressed_now,
        };
        let reg_res = guard.admit(regressed_evt, regressed_now);
        prop_assert_eq!(
            &reg_res,
            &Err(ReplayError::ClockRegressed {
                highest_now: now,
                now: regressed_now,
            })
        );
        if let Err(err) = reg_res {
            prop_assert_eq!(err.as_str(), "clock_regressed");
            prop_assert!(err.is_capacity_or_clock_fault());
        }
        prop_assert_eq!(guard.highest_now(), Some(now));
        prop_assert_eq!(guard.ledger_len(), 1);
    }

    #[test]
    fn guard_freshness_replay_binding_conflict_and_distinct_id_same_payload(
        id_a in non_zero_event_id_strategy(),
        id_b in non_zero_event_id_strategy(),
        payload_a in bytes32_strategy(),
        payload_b in bytes32_strategy(),
        now in 10_000u64..100_000u64,
        max_age in 1u64..500u64,
        max_future_skew in 0u64..500u64,
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(payload_a != payload_b);

        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(win, 4);

        let future_evt = PresentedEvent {
            event_id: id_a,
            payload_digest: payload_a,
            issued_at: now + max_future_skew + 1,
        };
        let fut_res = guard.admit(future_evt, now);
        prop_assert_eq!(
            &fut_res,
            &Err(ReplayError::NotYetValid {
                issued_at: now + max_future_skew + 1,
                now,
                max_future_skew,
            })
        );
        if let Err(err) = fut_res {
            prop_assert_eq!(err.as_str(), "not_yet_valid");
        }

        let stale_evt = PresentedEvent {
            event_id: id_a,
            payload_digest: payload_a,
            issued_at: now - max_age - 1,
        };
        let stale_res = guard.admit(stale_evt, now);
        prop_assert_eq!(
            &stale_res,
            &Err(ReplayError::Expired {
                issued_at: now - max_age - 1,
                now,
                max_age,
            })
        );
        if let Err(err) = stale_res {
            prop_assert_eq!(err.as_str(), "expired");
        }

        let fresh_a = PresentedEvent {
            event_id: id_a,
            payload_digest: payload_a,
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(fresh_a, now),
            Ok(Accepted {
                event_id: id_a,
                payload_digest: payload_a,
                issued_at: now,
                fresh_until: win.fresh_until(now),
            })
        );
        prop_assert!(guard.contains(&id_a));
        prop_assert_eq!(guard.ledger_len(), 1);

        let replay_res = guard.admit(fresh_a, now);
        prop_assert_eq!(
            &replay_res,
            &Err(ReplayError::Replay {
                event_id: id_a,
                first_seen_at: now,
            })
        );
        if let Err(err) = replay_res {
            prop_assert_eq!(err.as_str(), "replay");
        }

        let conflict_a = PresentedEvent {
            event_id: id_a,
            payload_digest: payload_b,
            issued_at: now,
        };
        let conflict_res = guard.admit(conflict_a, now);
        prop_assert_eq!(
            &conflict_res,
            &Err(ReplayError::BindingConflict {
                event_id: id_a,
                first_seen_at: now,
            })
        );
        if let Err(err) = conflict_res {
            prop_assert_eq!(err.as_str(), "binding_conflict");
        }

        let same_payload_new_id = PresentedEvent {
            event_id: id_b,
            payload_digest: payload_a,
            issued_at: now,
        };
        prop_assert!(guard.admit(same_payload_new_id, now).is_ok());
        prop_assert_eq!(guard.ledger_len(), 2);
    }

    #[test]
    fn guard_capacity_saturation_fails_closed_and_recovers_after_expiry(
        id_a in non_zero_event_id_strategy(),
        id_b in non_zero_event_id_strategy(),
        payload in bytes32_strategy(),
        now in 1_000u64..100_000u64,
        max_age in 1u64..500u64,
    ) {
        prop_assume!(id_a != id_b);

        let win = FreshnessWindow {
            max_age,
            max_future_skew: 0,
        };
        let mut guard = ReplayGuard::new(win, 1);

        let evt_a = PresentedEvent {
            event_id: id_a,
            payload_digest: payload,
            issued_at: now,
        };
        prop_assert!(guard.admit(evt_a, now).is_ok());
        prop_assert!(guard.is_saturated());
        prop_assert_eq!(guard.remaining_capacity(), 0);

        let evt_b_early = PresentedEvent {
            event_id: id_b,
            payload_digest: payload,
            issued_at: now,
        };
        let sat_res = guard.admit(evt_b_early, now);
        prop_assert_eq!(&sat_res, &Err(ReplayError::LedgerSaturated { capacity: 1 }));
        if let Err(err) = sat_res {
            prop_assert_eq!(err.as_str(), "ledger_saturated");
            prop_assert!(err.is_capacity_or_clock_fault());
        }
        prop_assert!(guard.contains(&id_a));
        prop_assert!(!guard.contains(&id_b));

        let later = now + max_age + 1;
        let evt_b_later = PresentedEvent {
            event_id: id_b,
            payload_digest: payload,
            issued_at: later,
        };
        prop_assert!(guard.admit(evt_b_later, later).is_ok());
        prop_assert!(!guard.contains(&id_a));
        prop_assert!(guard.contains(&id_b));

        // Re-presenting pruned evt_a at `later` is answered by freshness (`Expired`), never re-admitted.
        prop_assert_eq!(
            guard.admit(evt_a, later),
            Err(ReplayError::Expired {
                issued_at: now,
                now: later,
                max_age,
            })
        );
    }
}
