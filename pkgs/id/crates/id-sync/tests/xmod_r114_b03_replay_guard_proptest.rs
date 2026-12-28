//! Property-based tests for `id_sync::federation::slices::b03_replay_guard`.
//!
//! Covers freshness-window inclusive boundaries, null event ID rejection,
//! at-most-once replay and binding-conflict detection, payload reuse across
//! distinct event IDs, finite-capacity fail-closed saturation, expiry pruning,
//! and monotonic logical-clock regression refusal.

use id_sync::federation::slices::b03_replay_guard::{
    EventId, FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

fn arb_nonzero_id() -> impl Strategy<Value = EventId> {
    prop::array::uniform32(any::<u8>()).prop_filter("non-zero event ID", |id| *id != [0u8; 32])
}

fn arb_payload() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn freshness_window_bounds_and_malformed_rejection(
        max_age in 0u64..=10_000,
        max_future_skew in 0u64..=10_000,
        now in 0u64..=1_000_000,
        id_upper in arb_nonzero_id(),
        id_future in arb_nonzero_id(),
        id_lower in arb_nonzero_id(),
        id_expired in arb_nonzero_id(),
        payload in arb_payload(),
    ) {
        prop_assume!(id_upper != id_lower);

        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 8);

        // Null event ID is rejected before updating highest_now
        let malformed = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest: payload,
            issued_at: now,
        };
        let err = guard.admit(malformed, now);
        prop_assert_eq!(
            &err,
            &Err(ReplayError::MalformedEnvelope {
                event_id: [0u8; 32],
            })
        );
        if let Err(e) = err {
            prop_assert_eq!(e.as_str(), "malformed_envelope");
            prop_assert!(!e.is_capacity_or_clock_fault());
        }
        prop_assert_eq!(guard.highest_now(), None);

        // Inclusive future-skew boundary is admitted
        let max_allowed_future = now.saturating_add(max_future_skew);
        let at_future_edge = PresentedEvent {
            event_id: id_upper,
            payload_digest: payload,
            issued_at: max_allowed_future,
        };
        let accepted = guard.admit(at_future_edge, now);
        prop_assert!(accepted.is_ok());
        if let Ok(acc) = accepted {
            prop_assert_eq!(acc.event_id, id_upper);
            prop_assert_eq!(acc.fresh_until, window.fresh_until(max_allowed_future));
        }

        // One tick beyond max_future_skew is NotYetValid
        let too_future = max_allowed_future.saturating_add(1);
        if too_future > max_allowed_future {
            let res = guard.admit(
                PresentedEvent {
                    event_id: id_future,
                    payload_digest: payload,
                    issued_at: too_future,
                },
                now,
            );
            prop_assert_eq!(
                &res,
                &Err(ReplayError::NotYetValid {
                    issued_at: too_future,
                    now,
                    max_future_skew,
                })
            );
            if let Err(e) = res {
                prop_assert_eq!(e.as_str(), "not_yet_valid");
                prop_assert!(!e.is_capacity_or_clock_fault());
            }
        }

        // Inclusive max_age boundary is admitted; one tick older is Expired
        if now >= max_age {
            let oldest_fresh = now - max_age;
            let at_age_edge = PresentedEvent {
                event_id: id_lower,
                payload_digest: payload,
                issued_at: oldest_fresh,
            };
            let ok = guard.admit(at_age_edge, now);
            prop_assert!(ok.is_ok());
            if let Ok(acc) = ok {
                prop_assert_eq!(acc.fresh_until, now);
            }
        }

        if now > max_age {
            let expired_issued_at = now - max_age - 1;
            let res = guard.admit(
                PresentedEvent {
                    event_id: id_expired,
                    payload_digest: payload,
                    issued_at: expired_issued_at,
                },
                now,
            );
            prop_assert_eq!(
                &res,
                &Err(ReplayError::Expired {
                    issued_at: expired_issued_at,
                    now,
                    max_age,
                })
            );
            if let Err(e) = res {
                prop_assert_eq!(e.as_str(), "expired");
                prop_assert!(!e.is_capacity_or_clock_fault());
            }
        }
    }

    #[test]
    fn at_most_once_replay_binding_conflict_and_same_payload_distinct_id(
        id1 in arb_nonzero_id(),
        id2 in arb_nonzero_id(),
        payload1 in arb_payload(),
        payload2 in arb_payload(),
        max_age in 1u64..=5_000,
        base_time in 10_000u64..=100_000,
        delta_frac in 0u64..=5_000,
    ) {
        prop_assume!(id1 != id2);
        prop_assume!(payload1 != payload2);

        let delta = delta_frac % (max_age + 1);
        let window = FreshnessWindow {
            max_age,
            max_future_skew: 60,
        };
        let mut guard = ReplayGuard::new(window, 4);

        let evt1 = PresentedEvent {
            event_id: id1,
            payload_digest: payload1,
            issued_at: base_time,
        };
        prop_assert!(guard.admit(evt1, base_time).is_ok());
        prop_assert!(guard.contains(&id1));
        prop_assert_eq!(guard.ledger_len(), 1);

        let now_within = base_time + delta;

        // Identical re-presentation within freshness window -> Replay
        let replay = guard.admit(evt1, now_within);
        prop_assert_eq!(
            &replay,
            &Err(ReplayError::Replay {
                event_id: id1,
                first_seen_at: base_time,
            })
        );
        if let Err(e) = replay {
            prop_assert_eq!(e.as_str(), "replay");
        }

        // Same ID with different payload -> BindingConflict
        let conflict = guard.admit(
            PresentedEvent {
                event_id: id1,
                payload_digest: payload2,
                issued_at: base_time,
            },
            now_within,
        );
        prop_assert_eq!(
            &conflict,
            &Err(ReplayError::BindingConflict {
                event_id: id1,
                first_seen_at: base_time,
            })
        );
        if let Err(e) = conflict {
            prop_assert_eq!(e.as_str(), "binding_conflict");
        }

        // Distinct event ID with identical payload is accepted as a new assertion
        let evt2 = PresentedEvent {
            event_id: id2,
            payload_digest: payload1,
            issued_at: now_within,
        };
        prop_assert!(guard.admit(evt2, now_within).is_ok());
        prop_assert_eq!(guard.ledger_len(), 2);

        // Once expired, re-presenting evt1 is answered by Expired (never re-admitted)
        let after_expiry = base_time + max_age + 1;
        let late = guard.admit(evt1, after_expiry);
        prop_assert_eq!(
            late,
            Err(ReplayError::Expired {
                issued_at: base_time,
                now: after_expiry,
                max_age,
            })
        );
        prop_assert!(!guard.contains(&id1));
    }

    #[test]
    fn capacity_saturation_pruning_and_clock_regression_fail_closed(
        capacity in 1usize..=8,
        max_age in 1u64..=1_000,
        base_time in 10_000u64..=100_000,
        regress_by in 1u64..=500,
        payload in arb_payload(),
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew: 10,
        };
        let mut guard = ReplayGuard::new(window, capacity);
        prop_assert_eq!(guard.capacity(), capacity);
        prop_assert_eq!(guard.remaining_capacity(), capacity);
        prop_assert!(!guard.is_saturated());

        for idx in 0..capacity {
            let mut id = [0u8; 32];
            id[0] = (idx as u8).saturating_add(1);
            let evt = PresentedEvent {
                event_id: id,
                payload_digest: payload,
                issued_at: base_time,
            };
            prop_assert!(guard.admit(evt, base_time).is_ok());
        }

        prop_assert_eq!(guard.ledger_len(), capacity);
        prop_assert_eq!(guard.remaining_capacity(), 0);
        prop_assert!(guard.is_saturated());

        // Saturated ledger fails closed without evicting live entries
        let overflow_id = [0xffu8; 32];
        let sat = guard.admit(
            PresentedEvent {
                event_id: overflow_id,
                payload_digest: payload,
                issued_at: base_time,
            },
            base_time,
        );
        prop_assert_eq!(&sat, &Err(ReplayError::LedgerSaturated { capacity }));
        if let Err(e) = sat {
            prop_assert_eq!(e.as_str(), "ledger_saturated");
            prop_assert!(e.is_capacity_or_clock_fault());
        }
        prop_assert_eq!(guard.ledger_len(), capacity);

        // Regressed clock fails closed before any pruning or state change
        let regressed_now = base_time - regress_by;
        let reg = guard.admit(
            PresentedEvent {
                event_id: [0xfeu8; 32],
                payload_digest: payload,
                issued_at: regressed_now,
            },
            regressed_now,
        );
        prop_assert_eq!(
            &reg,
            &Err(ReplayError::ClockRegressed {
                highest_now: base_time,
                now: regressed_now,
            })
        );
        if let Err(e) = reg {
            prop_assert_eq!(e.as_str(), "clock_regressed");
            prop_assert!(e.is_capacity_or_clock_fault());
        }
        prop_assert_eq!(guard.highest_now(), Some(base_time));
        prop_assert_eq!(guard.ledger_len(), capacity);

        // Advancing past max_age prunes all expired entries and re-opens capacity
        let after_expiry = base_time + max_age + 1;
        let fresh_after_prune = guard.admit(
            PresentedEvent {
                event_id: overflow_id,
                payload_digest: payload,
                issued_at: after_expiry,
            },
            after_expiry,
        );
        prop_assert!(fresh_after_prune.is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);
        let mut first_id = [0u8; 32];
        first_id[0] = 1;
        prop_assert!(!guard.contains(&first_id));
        prop_assert!(guard.contains(&overflow_id));
    }
}
