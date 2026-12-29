//! Property-based audit suite for `id-sync` slice B03 (`b03_replay_guard`).
//!
//! Covers `FreshnessWindow` saturating bounds, at-most-once replay and binding
//! conflict rejection, fail-closed null-ID and clock-regression handling,
//! ledger capacity saturation with expiry-pruning recovery, and monotone
//! admission stream invariants (Refs #10206, #9110).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow, LogicalTime, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

fn non_zero_id() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>().prop_filter("event_id must be non-zero", |id| *id != [0u8; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn freshness_window_bounds_and_saturating_arithmetic(
        event_id in non_zero_id(),
        payload_digest in any::<[u8; 32]>(),
        max_age in 0u64..=10_000u64,
        max_future_skew in 0u64..=10_000u64,
        issued_at in any::<u64>(),
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let expected_fresh_until = issued_at.saturating_add(max_age);
        prop_assert_eq!(window.fresh_until(issued_at), expected_fresh_until);

        // Inclusive upper bound on age: now == fresh_until must be admitted.
        let mut guard_age = ReplayGuard::new(window, 4);
        let event = PresentedEvent {
            event_id,
            payload_digest,
            issued_at,
        };
        let accepted = guard_age.admit(event, expected_fresh_until);
        prop_assert!(accepted.is_ok());
        if let Ok(acc) = accepted {
            prop_assert_eq!(acc.event_id, event_id);
            prop_assert_eq!(acc.payload_digest, payload_digest);
            prop_assert_eq!(acc.issued_at, issued_at);
            prop_assert_eq!(acc.fresh_until, expected_fresh_until);
        }

        // One second past fresh_until must fail with Expired (when not saturated at u64::MAX).
        if let Some(expired_now) = expected_fresh_until.checked_add(1) {
            let mut guard_exp = ReplayGuard::new(window, 4);
            let res = guard_exp.admit(event, expired_now);
            prop_assert_eq!(&res, &Err(ReplayError::Expired {
                    issued_at,
                    now: expired_now,
                    max_age,
                }));
            if let Err(err) = res {
                prop_assert_eq!(err.as_str(), "expired");
                prop_assert!(!err.is_capacity_or_clock_fault());
                prop_assert!(!err.to_string().is_empty());
            }
            prop_assert_eq!(guard_exp.ledger_len(), 0);
        }

        // Inclusive upper bound on future skew: now = issued_at - max_future_skew (when representable).
        if let Some(skew_now) = issued_at.checked_sub(max_future_skew) {
            let mut guard_skew = ReplayGuard::new(window, 4);
            prop_assert!(guard_skew.admit(event, skew_now).is_ok());

            if let Some(too_early_now) = skew_now.checked_sub(1) {
                let mut guard_future = ReplayGuard::new(window, 4);
                let res = guard_future.admit(event, too_early_now);
                prop_assert_eq!(&res, &Err(ReplayError::NotYetValid {
                        issued_at,
                        now: too_early_now,
                        max_future_skew,
                    }));
                if let Err(err) = res {
                    prop_assert_eq!(err.as_str(), "not_yet_valid");
                    prop_assert!(!err.is_capacity_or_clock_fault());
                    prop_assert!(!err.to_string().is_empty());
                }
                prop_assert_eq!(guard_future.ledger_len(), 0);
            }
        }
    }

    #[test]
    fn at_most_once_replay_and_binding_conflict_invariants(
        id_a in non_zero_id(),
        id_b in non_zero_id(),
        payload_a in any::<[u8; 32]>(),
        payload_b in any::<[u8; 32]>(),
        issued_at in 1_000u64..=1_000_000u64,
        max_age in 10u64..=1_000u64,
        max_future_skew in 0u64..=100u64,
        step_delta in 0u64..=10u64,
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(payload_a != payload_b);

        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 8);
        let evt_a = PresentedEvent {
            event_id: id_a,
            payload_digest: payload_a,
            issued_at,
        };
        prop_assert!(guard.admit(evt_a, issued_at).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert!(guard.contains(&id_a));

        let later = issued_at.saturating_add(step_delta.min(max_age));

        // Identical re-presentation within freshness window -> Replay.
        let replay = guard.admit(evt_a, later);
        prop_assert_eq!(&replay, &Err(ReplayError::Replay {
                event_id: id_a,
                first_seen_at: issued_at,
            }));
        if let Err(err) = replay {
            prop_assert_eq!(err.as_str(), "replay");
            prop_assert!(!err.is_capacity_or_clock_fault());
        }
        prop_assert_eq!(guard.ledger_len(), 1);

        // Same event_id with altered payload_digest -> BindingConflict.
        let conflict = guard.admit(
            PresentedEvent {
                event_id: id_a,
                payload_digest: payload_b,
                issued_at,
            },
            later,
        );
        prop_assert_eq!(&conflict, &Err(ReplayError::BindingConflict {
                event_id: id_a,
                first_seen_at: issued_at,
            }));
        if let Err(err) = conflict {
            prop_assert_eq!(err.as_str(), "binding_conflict");
            prop_assert!(!err.is_capacity_or_clock_fault());
        }
        prop_assert_eq!(guard.ledger_len(), 1);

        // Distinct event_id with identical payload_digest is a distinct assertion -> Accepted.
        let distinct = guard.admit(
            PresentedEvent {
                event_id: id_b,
                payload_digest: payload_a,
                issued_at,
            },
            later,
        );
        prop_assert!(distinct.is_ok());
        prop_assert_eq!(guard.ledger_len(), 2);
        prop_assert!(guard.contains(&id_b));
    }

    #[test]
    fn null_event_id_and_clock_regression_fail_closed(
        valid_id in non_zero_id(),
        other_id in non_zero_id(),
        payload in any::<[u8; 32]>(),
        now in 100u64..=1_000_000u64,
        regress_by in 1u64..=100u64,
    ) {
        prop_assume!(valid_id != other_id);
        let window = FreshnessWindow {
            max_age: 600,
            max_future_skew: 60,
        };
        let mut guard = ReplayGuard::new(window, 4);

        // Null event_id must fail closed before updating highest_now.
        let null_evt = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest: payload,
            issued_at: now,
        };
        let null_res = guard.admit(null_evt, now);
        prop_assert_eq!(&null_res, &Err(ReplayError::MalformedEnvelope {
                event_id: [0u8; 32],
            }));
        if let Err(err) = null_res {
            prop_assert_eq!(err.as_str(), "malformed_envelope");
            prop_assert!(!err.is_capacity_or_clock_fault());
        }
        prop_assert_eq!(guard.highest_now(), None);
        prop_assert_eq!(guard.ledger_len(), 0);

        // Admit a valid event to anchor highest_now.
        let first = PresentedEvent {
            event_id: valid_id,
            payload_digest: payload,
            issued_at: now,
        };
        prop_assert!(guard.admit(first, now).is_ok());
        prop_assert_eq!(guard.highest_now(), Some(now));

        // Regressed clock must fail closed without mutating highest_now or ledger.
        let regressed_now = now - regress_by;
        let reg_res = guard.admit(
            PresentedEvent {
                event_id: other_id,
                payload_digest: payload,
                issued_at: regressed_now,
            },
            regressed_now,
        );
        prop_assert_eq!(&reg_res, &Err(ReplayError::ClockRegressed {
                highest_now: now,
                now: regressed_now,
            }));
        if let Err(err) = reg_res {
            prop_assert_eq!(err.as_str(), "clock_regressed");
            prop_assert!(err.is_capacity_or_clock_fault());
        }
        prop_assert_eq!(guard.highest_now(), Some(now));
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert!(!guard.contains(&other_id));
    }

    #[test]
    fn capacity_saturation_and_expiry_pruning_recovery(
        capacity in 1usize..=8usize,
        max_age in 5u64..=500u64,
        base_time in 1_000u64..=100_000u64,
        seed_byte in 1u8..=200u8,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew: 10,
        };
        let mut guard = ReplayGuard::new(window, capacity);
        prop_assert_eq!(guard.capacity(), capacity);
        prop_assert_eq!(guard.window(), window);

        let mut admitted_ids = Vec::with_capacity(capacity);
        for i in 0..capacity {
            let mut id = [seed_byte; 32];
            id[0] = u8::try_from(i + 1).unwrap_or(1);
            let evt = PresentedEvent {
                event_id: id,
                payload_digest: [seed_byte; 32],
                issued_at: base_time,
            };
            prop_assert!(guard.admit(evt, base_time).is_ok());
            admitted_ids.push(id);
        }

        prop_assert!(guard.is_saturated());
        prop_assert_eq!(guard.remaining_capacity(), 0);
        prop_assert_eq!(guard.ledger_len(), capacity);

        // Next distinct fresh event must fail closed with LedgerSaturated.
        let mut overflow_id = [seed_byte; 32];
        overflow_id[0] = 250;
        let overflow_evt = PresentedEvent {
            event_id: overflow_id,
            payload_digest: [seed_byte; 32],
            issued_at: base_time,
        };
        let sat = guard.admit(overflow_evt, base_time);
        prop_assert_eq!(&sat, &Err(ReplayError::LedgerSaturated { capacity }));
        if let Err(err) = sat {
            prop_assert_eq!(err.as_str(), "ledger_saturated");
            prop_assert!(err.is_capacity_or_clock_fault());
        }
        // No live entry was evicted.
        for id in &admitted_ids {
            prop_assert!(guard.contains(id));
        }

        // Advance logical time past expiry of all initial entries.
        let after_expiry = base_time.saturating_add(max_age).saturating_add(1);
        let fresh_evt = PresentedEvent {
            event_id: overflow_id,
            payload_digest: [seed_byte; 32],
            issued_at: after_expiry,
        };
        prop_assert!(guard.admit(fresh_evt, after_expiry).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert!(guard.contains(&overflow_id));

        // Re-presenting an expired & pruned original event must yield Expired, never re-admit.
        let old_evt = PresentedEvent {
            event_id: admitted_ids[0],
            payload_digest: [seed_byte; 32],
            issued_at: base_time,
        };
        prop_assert_eq!(
            guard.admit(old_evt, after_expiry),
            Err(ReplayError::Expired {
                issued_at: base_time,
                now: after_expiry,
                max_age,
            })
        );
    }

    #[test]
    fn monotone_event_stream_ledger_invariants(
        capacity in 1usize..=6usize,
        max_age in 1u64..=40u64,
        max_future_skew in 0u64..=10u64,
        steps in prop::collection::vec((1u8..=12u8, 0u8..=4u8, 0u64..=15u64, -15i64..=15i64), 1..=24),
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, capacity);
        let mut now: LogicalTime = 1_000;
        // Last admitted issued_at per event_id. Production prunes a ledger
        // entry once it can no longer be presented as fresh
        // (b03_replay_guard::prune retains only now <= fresh_until), so the
        // at-most-once contract binds while the entry is retained: a fresh
        // re-presentation of the same id is admitted only after the prior
        // entry has expired and been pruned.
        let mut last_admitted: BTreeMap<[u8; 32], u64> = BTreeMap::new();
        let mut prev_highest: Option<LogicalTime> = None;

        for (id_byte, payload_byte, dt, issue_offset) in steps {
            now = now.saturating_add(dt);
            let issued_at = if issue_offset >= 0 {
                now.saturating_add(issue_offset.unsigned_abs())
            } else {
                now.saturating_sub(issue_offset.unsigned_abs())
            };
            let event_id = [id_byte; 32];
            let evt = PresentedEvent {
                event_id,
                payload_digest: [payload_byte; 32],
                issued_at,
            };

            if guard.admit(evt, now).is_ok() {
                // At-most-once while retained: any prior admission of this
                // event_id must have expired (been pruned) before this one.
                if let Some(prev_issued_at) = last_admitted.get(&event_id) {
                    prop_assert!(now > prev_issued_at.saturating_add(max_age));
                }
                last_admitted.insert(event_id, issued_at);
                prop_assert!(guard.contains(&event_id));
            }

            prop_assert!(guard.ledger_len() <= guard.capacity());
            prop_assert_eq!(
                guard.remaining_capacity(),
                guard.capacity().saturating_sub(guard.ledger_len())
            );
            prop_assert_eq!(guard.is_saturated(), guard.ledger_len() >= guard.capacity());

            if let (Some(prev), Some(curr)) = (prev_highest, guard.highest_now()) {
                prop_assert!(curr >= prev);
            }
            prev_highest = guard.highest_now();
        }
    }
}
