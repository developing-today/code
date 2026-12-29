//! Property-based tests for `id_sync::federation::slices::b03_replay_guard` (Refs #10206).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::federation::slices::b03_replay_guard::{
    EventId, FreshnessWindow, LogicalTime, PayloadId, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

fn nonzero_id(byte: u8, tag: u8) -> EventId {
    let mut id = [byte; 32];
    id[0] = byte | 1;
    id[31] = tag;
    id
}

fn payload(byte: u8) -> PayloadId {
    [byte; 32]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn freshness_window_saturation_and_admission_bounds(
        max_age in 0u64..10_000,
        max_future_skew in 0u64..10_000,
        now in 10_000u64..100_000,
        id_byte in any::<u8>(),
        pay_byte in any::<u8>(),
    ) {
        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        prop_assert_eq!(win.fresh_until(LogicalTime::MAX), LogicalTime::MAX);

        let mut guard = ReplayGuard::new(win, 8);
        prop_assert_eq!(guard.window(), win);
        prop_assert_eq!(guard.highest_now(), None);

        // All-zero event_id is rejected as MalformedEnvelope without advancing highest_now.
        let malformed = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest: payload(pay_byte),
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(malformed, now),
            Err(ReplayError::MalformedEnvelope { event_id: [0u8; 32] })
        );
        prop_assert_eq!(guard.highest_now(), None);

        // Future skew boundary: now + max_future_skew + 1 fails NotYetValid.
        let too_future = now.saturating_add(max_future_skew).saturating_add(1);
        let ev_future = PresentedEvent {
            event_id: nonzero_id(id_byte, 1),
            payload_digest: payload(pay_byte),
            issued_at: too_future,
        };
        prop_assert_eq!(
            guard.admit(ev_future, now),
            Err(ReplayError::NotYetValid {
                issued_at: too_future,
                now,
                max_future_skew,
            })
        );
        prop_assert_eq!(guard.highest_now(), Some(now));

        // Clock regression fails closed without mutating highest_now.
        let ev_ok = PresentedEvent {
            event_id: nonzero_id(id_byte, 2),
            payload_digest: payload(pay_byte),
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(ev_ok, now - 1),
            Err(ReplayError::ClockRegressed {
                highest_now: now,
                now: now - 1,
            })
        );
        prop_assert_eq!(guard.highest_now(), Some(now));

        // Expired boundary: now > issued_at + max_age fails Expired.
        if now > max_age {
            let too_old = now - max_age - 1;
            let ev_old = PresentedEvent {
                event_id: nonzero_id(id_byte, 3),
                payload_digest: payload(pay_byte),
                issued_at: too_old,
            };
            prop_assert_eq!(
                guard.admit(ev_old, now),
                Err(ReplayError::Expired {
                    issued_at: too_old,
                    now,
                    max_age,
                })
            );
        }
    }

    #[test]
    fn replay_vs_binding_conflict_and_capacity_conservation(
        capacity in 1usize..12,
        now in 100u64..10_000,
        max_age in 10u64..5_000,
    ) {
        let win = FreshnessWindow {
            max_age,
            max_future_skew: 50,
        };
        let mut guard = ReplayGuard::new(win, capacity);

        for i in 0..capacity {
            let ev = PresentedEvent {
                event_id: nonzero_id(i as u8, 7),
                payload_digest: payload(i as u8),
                issued_at: now,
            };
            let accepted = guard.admit(ev, now).unwrap();
            prop_assert_eq!(accepted.event_id, ev.event_id);
            prop_assert_eq!(accepted.payload_digest, ev.payload_digest);
            prop_assert_eq!(accepted.issued_at, now);
            prop_assert_eq!(accepted.fresh_until, win.fresh_until(now));
            prop_assert!(guard.contains(&ev.event_id));
            prop_assert_eq!(guard.ledger_len() + guard.remaining_capacity(), guard.capacity());
            prop_assert_eq!(guard.is_saturated(), guard.remaining_capacity() == 0);
        }

        prop_assert!(guard.is_saturated());

        // Exact re-presentation returns Replay.
        let first_ev = PresentedEvent {
            event_id: nonzero_id(0, 7),
            payload_digest: payload(0),
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(first_ev, now),
            Err(ReplayError::Replay {
                event_id: first_ev.event_id,
                first_seen_at: now,
            })
        );

        // Same event_id with altered payload_digest returns BindingConflict.
        let conflict_ev = PresentedEvent {
            event_id: nonzero_id(0, 7),
            payload_digest: payload(0xFF),
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(conflict_ev, now),
            Err(ReplayError::BindingConflict {
                event_id: conflict_ev.event_id,
                first_seen_at: now,
            })
        );

        // New event at saturation returns LedgerSaturated.
        let overflow_ev = PresentedEvent {
            event_id: nonzero_id(200, 9),
            payload_digest: payload(9),
            issued_at: now,
        };
        let sat_err = guard.admit(overflow_ev, now).unwrap_err();
        prop_assert_eq!(&sat_err, &ReplayError::LedgerSaturated { capacity });
        prop_assert!(sat_err.is_capacity_or_clock_fault());
        prop_assert!(!sat_err.as_str().is_empty());
    }

    #[test]
    fn pruning_reclaims_expired_capacity_without_reopening_replay(
        max_age in 1u64..1_000,
        now in 10u64..10_000,
    ) {
        let win = FreshnessWindow {
            max_age,
            max_future_skew: 10,
        };
        let mut guard = ReplayGuard::new(win, 1);

        let ev1 = PresentedEvent {
            event_id: nonzero_id(1, 1),
            payload_digest: payload(1),
            issued_at: now,
        };
        guard.admit(ev1, now).unwrap();
        prop_assert!(guard.is_saturated());

        // Advance clock strictly past ev1's fresh_until so ev1 is pruned.
        let later = win.fresh_until(now).saturating_add(1);
        let ev2 = PresentedEvent {
            event_id: nonzero_id(2, 2),
            payload_digest: payload(2),
            issued_at: later,
        };
        guard.admit(ev2, later).unwrap();
        prop_assert!(!guard.contains(&ev1.event_id));
        prop_assert!(guard.contains(&ev2.event_id));
        prop_assert_eq!(guard.ledger_len(), 1);

        // Re-presenting pruned ev1 still fails closed with Expired.
        let err = guard.admit(ev1, later).unwrap_err();
        prop_assert_eq!(
            &err,
            &ReplayError::Expired {
                issued_at: now,
                now: later,
                max_age,
            }
        );
        prop_assert!(!err.is_capacity_or_clock_fault());
        prop_assert!(!err.as_str().is_empty());
    }
}
