// ABI.md drift audit (2027-01-02T15:09:12Z, base 284e00a3bab9): pure-Rust proptest suite
// for id_sync::federation::slices::b03_replay_guard (ReplayGuard, FreshnessWindow,
// ReplayError, #10206, #4406). Contains zero C/Roc FFI or ABI symbols;
// no ABI.md drift detected. Refs #20792
//! Property-based audit tests for `id_sync::federation::slices::b03_replay_guard`
//! (slice B03, #10206; `id-sync` crate split, #4406).
//!
//! Covers freshness-window saturation boundaries, fail-closed clock regression,
//! rejection precedence (`MalformedEnvelope` > `ClockRegressed` > `NotYetValid` /
//! `Expired` > `BindingConflict` / `Replay` > `LedgerSaturated`), at-most-once
//! admission, pruning after expiry, and full state-machine equivalence against
//! an independent reference oracle.

use std::collections::BTreeMap;

use id_sync::federation::slices::b03_replay_guard::{
    Accepted, Binding, EventId, FreshnessWindow, LogicalTime, PayloadId, PresentedEvent,
    ReplayError, ReplayGuard,
};
use proptest::prelude::*;

fn non_null_event_id() -> impl Strategy<Value = EventId> {
    (1u8..=u8::MAX, any::<u8>()).prop_map(|(first, rest)| {
        let mut id = [rest; 32];
        id[0] = first;
        id
    })
}

fn small_event_id() -> impl Strategy<Value = EventId> {
    (0u8..=6u8).prop_map(|b| [b; 32])
}

fn payload_id() -> impl Strategy<Value = PayloadId> {
    any::<u8>().prop_map(|b| [b; 32])
}

fn bounded_window() -> impl Strategy<Value = FreshnessWindow> {
    (0u64..=500u64, 0u64..=100u64).prop_map(|(max_age, max_future_skew)| FreshnessWindow {
        max_age,
        max_future_skew,
    })
}

fn oracle_admit(
    window: FreshnessWindow,
    capacity: usize,
    ledger: &mut BTreeMap<EventId, Binding>,
    highest_now: &mut Option<LogicalTime>,
    event: PresentedEvent,
    now: LogicalTime,
) -> Result<Accepted, ReplayError> {
    if event.event_id == [0u8; 32] {
        return Err(ReplayError::MalformedEnvelope {
            event_id: event.event_id,
        });
    }
    if let Some(prev) = *highest_now
        && now < prev
    {
        return Err(ReplayError::ClockRegressed {
            highest_now: prev,
            now,
        });
    }
    *highest_now = Some(now);
    ledger.retain(|_, binding| now <= binding.issued_at.saturating_add(window.max_age));

    if event.issued_at > now.saturating_add(window.max_future_skew) {
        return Err(ReplayError::NotYetValid {
            issued_at: event.issued_at,
            now,
            max_future_skew: window.max_future_skew,
        });
    }
    let fresh_until = event.issued_at.saturating_add(window.max_age);
    if now > fresh_until {
        return Err(ReplayError::Expired {
            issued_at: event.issued_at,
            now,
            max_age: window.max_age,
        });
    }
    if let Some(prior) = ledger.get(&event.event_id) {
        let first_seen_at = prior.issued_at;
        if *prior != event.binding() {
            return Err(ReplayError::BindingConflict {
                event_id: event.event_id,
                first_seen_at,
            });
        }
        return Err(ReplayError::Replay {
            event_id: event.event_id,
            first_seen_at,
        });
    }
    if ledger.len() >= capacity {
        return Err(ReplayError::LedgerSaturated { capacity });
    }
    ledger.insert(event.event_id, event.binding());
    Ok(Accepted {
        event_id: event.event_id,
        payload_digest: event.payload_digest,
        issued_at: event.issued_at,
        fresh_until,
    })
}

proptest! {
    #[test]
    fn freshness_window_bounds_and_saturation(
        issued_at in any::<u64>(),
        max_age in any::<u64>(),
        max_future_skew in any::<u64>(),
        delta in 0u64..=1000u64,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let until = window.fresh_until(issued_at);
        prop_assert_eq!(until, issued_at.saturating_add(max_age));
        prop_assert!(until >= issued_at);
        prop_assert!(until >= max_age);

        let later_issued = issued_at.saturating_add(delta);
        prop_assert!(window.fresh_until(later_issued) >= until);

        let wider = FreshnessWindow {
            max_age: max_age.saturating_add(delta),
            max_future_skew,
        };
        prop_assert!(wider.fresh_until(issued_at) >= until);
    }

    #[test]
    fn null_event_id_always_malformed_without_mutating_state(
        window in bounded_window(),
        capacity in 0usize..=4usize,
        seed_id in non_null_event_id(),
        payload in payload_id(),
        t_init in 100u64..=1000u64,
        t_null in 0u64..=2000u64,
        issued_null in 0u64..=2000u64,
    ) {
        let mut guard = ReplayGuard::new(window, capacity);
        let init_evt = PresentedEvent {
            event_id: seed_id,
            payload_digest: payload,
            issued_at: t_init,
        };
        let _ = guard.admit(init_evt, t_init);
        let before_len = guard.ledger_len();
        let before_highest = guard.highest_now();
        let before_contains = guard.contains(&seed_id);

        let null_evt = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest: payload,
            issued_at: issued_null,
        };
        let res = guard.admit(null_evt, t_null);
        prop_assert_eq!(
            &res,
            &Err(ReplayError::MalformedEnvelope {
                event_id: [0u8; 32],
            })
        );
        if let Err(err) = res {
            prop_assert_eq!(err.as_str(), "malformed_envelope");
            prop_assert!(!err.is_capacity_or_clock_fault());
        }
        prop_assert_eq!(guard.ledger_len(), before_len);
        prop_assert_eq!(guard.highest_now(), before_highest);
        prop_assert_eq!(guard.contains(&seed_id), before_contains);
    }

    #[test]
    fn clock_regression_fail_closed_without_pruning(
        window in bounded_window(),
        capacity in 1usize..=4usize,
        id_a in non_null_event_id(),
        id_b in non_null_event_id(),
        payload in payload_id(),
        t1 in 1u64..=10_000u64,
        regress_by in 1u64..=10_000u64,
    ) {
        let mut guard = ReplayGuard::new(window, capacity);
        let first = PresentedEvent {
            event_id: id_a,
            payload_digest: payload,
            issued_at: t1,
        };
        let accepted = guard.admit(first, t1);
        prop_assert!(accepted.is_ok());

        let t2 = t1.saturating_sub(regress_by);
        prop_assume!(t2 < t1);

        let second = PresentedEvent {
            event_id: id_b,
            payload_digest: payload,
            issued_at: t2,
        };
        let res = guard.admit(second, t2);
        prop_assert_eq!(
            &res,
            &Err(ReplayError::ClockRegressed {
                highest_now: t1,
                now: t2,
            })
        );
        if let Err(err) = res {
            prop_assert_eq!(err.as_str(), "clock_regressed");
            prop_assert!(err.is_capacity_or_clock_fault());
        }
        prop_assert_eq!(guard.highest_now(), Some(t1));
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert!(guard.contains(&id_a));
    }

    #[test]
    fn at_most_once_binding_conflict_and_distinct_id_same_payload(
        window in bounded_window(),
        id_a in non_null_event_id(),
        id_b in non_null_event_id(),
        payload_a in payload_id(),
        payload_b in payload_id(),
        now in 100u64..=5_000u64,
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(payload_a != payload_b);

        let mut guard = ReplayGuard::new(window, 2);
        let evt_a = PresentedEvent {
            event_id: id_a,
            payload_digest: payload_a,
            issued_at: now,
        };
        let expected_fresh_until = window.fresh_until(now);
        prop_assert_eq!(
            guard.admit(evt_a, now),
            Ok(Accepted {
                event_id: id_a,
                payload_digest: payload_a,
                issued_at: now,
                fresh_until: expected_fresh_until,
            })
        );

        // Exact replay within freshness window is rejected as Replay.
        let replay_res = guard.admit(evt_a, expected_fresh_until);
        prop_assert_eq!(
            &replay_res,
            &Err(ReplayError::Replay {
                event_id: id_a,
                first_seen_at: now,
            })
        );
        if let Err(err) = replay_res {
            prop_assert_eq!(err.as_str(), "replay");
            prop_assert!(!err.is_capacity_or_clock_fault());
        }

        // Same event_id with altered payload_digest is rejected as BindingConflict.
        let conflict_evt = PresentedEvent {
            event_id: id_a,
            payload_digest: payload_b,
            issued_at: now,
        };
        let conflict_res = guard.admit(conflict_evt, expected_fresh_until);
        prop_assert_eq!(
            &conflict_res,
            &Err(ReplayError::BindingConflict {
                event_id: id_a,
                first_seen_at: now,
            })
        );
        if let Err(err) = conflict_res {
            prop_assert_eq!(err.as_str(), "binding_conflict");
            prop_assert!(!err.is_capacity_or_clock_fault());
        }

        // Distinct event_id carrying the identical payload_digest is a new assertion.
        let distinct_evt = PresentedEvent {
            event_id: id_b,
            payload_digest: payload_a,
            issued_at: expected_fresh_until,
        };
        prop_assert!(guard.admit(distinct_evt, expected_fresh_until).is_ok());
        prop_assert_eq!(guard.ledger_len(), 2);
        prop_assert!(guard.is_saturated());
        prop_assert_eq!(guard.remaining_capacity(), 0);
    }

    #[test]
    fn freshness_precedence_over_replay_and_saturation(
        max_age in 0u64..=500u64,
        max_future_skew in 0u64..=100u64,
        id_a in non_null_event_id(),
        id_b in non_null_event_id(),
        payload in payload_id(),
        issued_at in 100u64..=5_000u64,
        extra_age in 1u64..=500u64,
        extra_skew in 1u64..=500u64,
    ) {
        prop_assume!(id_a != id_b);
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 1);

        let evt_a = PresentedEvent {
            event_id: id_a,
            payload_digest: payload,
            issued_at,
        };
        prop_assert!(guard.admit(evt_a, issued_at).is_ok());
        prop_assert!(guard.is_saturated());

        // On a saturated ledger, a future event is NotYetValid (not LedgerSaturated).
        let future_issued = issued_at
            .saturating_add(max_future_skew)
            .saturating_add(extra_skew);
        let future_evt = PresentedEvent {
            event_id: id_b,
            payload_digest: payload,
            issued_at: future_issued,
        };
        let future_res = guard.admit(future_evt, issued_at);
        prop_assert_eq!(
            &future_res,
            &Err(ReplayError::NotYetValid {
                issued_at: future_issued,
                now: issued_at,
                max_future_skew,
            })
        );
        if let Err(err) = future_res {
            prop_assert_eq!(err.as_str(), "not_yet_valid");
            prop_assert!(!err.is_capacity_or_clock_fault());
        }

        // After expiry, re-presenting id_a is Expired (never Replay, never re-admitted)
        // and the expired entry has been pruned from the ledger.
        let expired_now = window.fresh_until(issued_at).saturating_add(extra_age);
        let expired_res = guard.admit(evt_a, expired_now);
        prop_assert_eq!(
            &expired_res,
            &Err(ReplayError::Expired {
                issued_at,
                now: expired_now,
                max_age,
            })
        );
        if let Err(err) = expired_res {
            prop_assert_eq!(err.as_str(), "expired");
            prop_assert!(!err.is_capacity_or_clock_fault());
        }
        prop_assert!(!guard.contains(&id_a));
        prop_assert_eq!(guard.ledger_len(), 0);
        prop_assert_eq!(guard.remaining_capacity(), 1);
    }

    #[test]
    fn saturation_blocks_new_events_but_preserves_replay_detection_and_recovers_after_prune(
        max_age in 0u64..=300u64,
        max_future_skew in 0u64..=50u64,
        id_a in non_null_event_id(),
        id_b in non_null_event_id(),
        payload in payload_id(),
        t0 in 100u64..=5_000u64,
    ) {
        prop_assume!(id_a != id_b);
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 1);

        let evt_a = PresentedEvent {
            event_id: id_a,
            payload_digest: payload,
            issued_at: t0,
        };
        prop_assert!(guard.admit(evt_a, t0).is_ok());

        // At inclusive expiry boundary, id_a is still live so id_b hits LedgerSaturated.
        let boundary = window.fresh_until(t0);
        let evt_b_boundary = PresentedEvent {
            event_id: id_b,
            payload_digest: payload,
            issued_at: boundary,
        };
        let sat_res = guard.admit(evt_b_boundary, boundary);
        prop_assert_eq!(&sat_res, &Err(ReplayError::LedgerSaturated { capacity: 1 }));
        if let Err(err) = sat_res {
            prop_assert_eq!(err.as_str(), "ledger_saturated");
            prop_assert!(err.is_capacity_or_clock_fault());
        }
        prop_assert!(guard.contains(&id_a));
        prop_assert!(!guard.contains(&id_b));

        // Re-presenting id_a at the inclusive boundary still reports Replay, not LedgerSaturated.
        prop_assert_eq!(
            guard.admit(evt_a, boundary),
            Err(ReplayError::Replay {
                event_id: id_a,
                first_seen_at: t0,
            })
        );

        // One logical second past boundary, id_a is pruned and id_b is admitted.
        let after = boundary.saturating_add(1);
        let evt_b_after = PresentedEvent {
            event_id: id_b,
            payload_digest: payload,
            issued_at: after,
        };
        prop_assert!(guard.admit(evt_b_after, after).is_ok());
        prop_assert!(!guard.contains(&id_a));
        prop_assert!(guard.contains(&id_b));
        prop_assert_eq!(guard.ledger_len(), 1);
    }

    #[test]
    fn reference_model_state_machine_equivalence(
        window in bounded_window(),
        capacity in 0usize..=4usize,
        steps in proptest::collection::vec(
            (small_event_id(), payload_id(), 0u64..=800u64, 0u64..=800u64),
            1..=40,
        ),
    ) {
        let mut guard = ReplayGuard::new(window, capacity);
        let mut oracle_ledger = BTreeMap::new();
        let mut oracle_highest_now = None;

        prop_assert_eq!(guard.window(), window);
        prop_assert_eq!(guard.capacity(), capacity);
        prop_assert_eq!(guard.ledger_len(), 0);
        prop_assert_eq!(guard.remaining_capacity(), capacity);
        prop_assert_eq!(guard.is_saturated(), capacity == 0);
        prop_assert_eq!(guard.highest_now(), None);

        for (event_id, payload_digest, issued_at, now) in steps {
            let event = PresentedEvent {
                event_id,
                payload_digest,
                issued_at,
            };
            let actual = guard.admit(event, now);
            let expected = oracle_admit(
                window,
                capacity,
                &mut oracle_ledger,
                &mut oracle_highest_now,
                event,
                now,
            );
            prop_assert_eq!(&actual, &expected);

            if let Err(err) = &actual {
                prop_assert!(!err.as_str().is_empty());
                let rendered = format!("{err}");
                prop_assert!(!rendered.is_empty());
            }

            prop_assert_eq!(guard.ledger_len(), oracle_ledger.len());
            prop_assert_eq!(
                guard.remaining_capacity(),
                capacity.saturating_sub(oracle_ledger.len())
            );
            prop_assert_eq!(guard.is_saturated(), oracle_ledger.len() >= capacity);
            prop_assert_eq!(guard.highest_now(), oracle_highest_now);
            prop_assert_eq!(guard.contains(&event_id), oracle_ledger.contains_key(&event_id));
        }
    }
}
