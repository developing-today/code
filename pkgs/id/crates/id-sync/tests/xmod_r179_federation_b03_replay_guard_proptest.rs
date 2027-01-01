//! Property-based tests for `id_sync::federation::slices::b03_replay_guard` (Run 179, Refs #10206, #9110).

use id_sync::federation::slices::b03_replay_guard::{
    EventId, FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

fn nonzero_id_strategy() -> impl Strategy<Value = EventId> {
    any::<EventId>().prop_filter("event_id must be non-zero", |id| *id != [0_u8; 32])
}

proptest! {
    #[test]
    fn null_event_id_is_always_malformed(
        max_age in any::<u64>(),
        max_future_skew in any::<u64>(),
        capacity in 0_usize..=16_usize,
        payload_digest in any::<[u8; 32]>(),
        issued_at in any::<u64>(),
        now in any::<u64>(),
    ) {
        let mut guard = ReplayGuard::new(
            FreshnessWindow {
                max_age,
                max_future_skew,
            },
            capacity,
        );
        let event = PresentedEvent {
            event_id: [0_u8; 32],
            payload_digest,
            issued_at,
        };
        let res = guard.admit(event, now);
        prop_assert_eq!(
            &res,
            &Err(ReplayError::MalformedEnvelope {
                event_id: [0_u8; 32]
            })
        );
        if let Err(err) = res {
            prop_assert_eq!(err.as_str(), "malformed_envelope");
            prop_assert!(!err.is_capacity_or_clock_fault());
        }
        prop_assert_eq!(guard.ledger_len(), 0);
        prop_assert_eq!(guard.highest_now(), None);
    }

    #[test]
    fn freshness_boundaries_are_exact_and_inclusive(
        event_id in nonzero_id_strategy(),
        payload_digest in any::<[u8; 32]>(),
        issued_at in 1_000_u64..=10_000_000_u64,
        max_age in 0_u64..=10_000_u64,
        max_future_skew in 0_u64..=10_000_u64,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let event = PresentedEvent {
            event_id,
            payload_digest,
            issued_at,
        };

        // Exact upper freshness boundary: now == issued_at + max_age is accepted.
        let mut guard_ok = ReplayGuard::new(window, 4);
        let upper = window.fresh_until(issued_at);
        let Ok(accepted) = guard_ok.admit(event, upper) else {
            return Err(TestCaseError::fail("event at exact fresh_until boundary must be accepted"));
        };
        prop_assert_eq!(accepted.event_id, event_id);
        prop_assert_eq!(accepted.fresh_until, upper);
        prop_assert!(guard_ok.contains(&event_id));

        // One second past upper boundary is Expired.
        let mut guard_exp = ReplayGuard::new(window, 4);
        prop_assert_eq!(
            guard_exp.admit(event, upper + 1),
            Err(ReplayError::Expired {
                issued_at,
                now: upper + 1,
                max_age,
            })
        );

        // One second beyond future skew is NotYetValid.
        if issued_at > max_future_skew {
            let too_early = issued_at - max_future_skew - 1;
            let mut guard_early = ReplayGuard::new(window, 4);
            prop_assert_eq!(
                guard_early.admit(event, too_early),
                Err(ReplayError::NotYetValid {
                    issued_at,
                    now: too_early,
                    max_future_skew,
                })
            );
        }
    }

    #[test]
    fn replay_binding_conflict_and_distinct_id_same_payload(
        id_a in nonzero_id_strategy(),
        id_b in nonzero_id_strategy(),
        payload_a in any::<[u8; 32]>(),
        issued_at in 1_000_u64..=10_000_000_u64,
        max_age in 10_u64..=5_000_u64,
    ) {
        prop_assume!(id_a != id_b);
        let mut guard = ReplayGuard::new(
            FreshnessWindow {
                max_age,
                max_future_skew: 60,
            },
            4,
        );
        let evt_a = PresentedEvent {
            event_id: id_a,
            payload_digest: payload_a,
            issued_at,
        };
        prop_assert!(guard.admit(evt_a, issued_at).is_ok());

        // Exact re-presentation is Replay.
        prop_assert_eq!(
            guard.admit(evt_a, issued_at),
            Err(ReplayError::Replay {
                event_id: id_a,
                first_seen_at: issued_at,
            })
        );

        // Same event_id with altered payload_digest is BindingConflict.
        let mut mutated_payload = payload_a;
        mutated_payload[0] ^= 0xFF;
        let conflicting = PresentedEvent {
            event_id: id_a,
            payload_digest: mutated_payload,
            issued_at,
        };
        prop_assert_eq!(
            guard.admit(conflicting, issued_at),
            Err(ReplayError::BindingConflict {
                event_id: id_a,
                first_seen_at: issued_at,
            })
        );

        // Different event_id with identical payload_digest is accepted as a new assertion.
        let evt_b = PresentedEvent {
            event_id: id_b,
            payload_digest: payload_a,
            issued_at,
        };
        prop_assert!(guard.admit(evt_b, issued_at).is_ok());
        prop_assert_eq!(guard.ledger_len(), 2);
    }

    #[test]
    fn clock_regression_fails_closed_without_mutating_highest_now(
        id_a in nonzero_id_strategy(),
        id_b in nonzero_id_strategy(),
        payload in any::<[u8; 32]>(),
        now_high in 100_u64..=10_000_000_u64,
        backstep in 1_u64..=100_u64,
    ) {
        let mut guard = ReplayGuard::new(
            FreshnessWindow {
                max_age: 600,
                max_future_skew: 60,
            },
            4,
        );
        let first = PresentedEvent {
            event_id: id_a,
            payload_digest: payload,
            issued_at: now_high,
        };
        prop_assert!(guard.admit(first, now_high).is_ok());
        prop_assert_eq!(guard.highest_now(), Some(now_high));

        let now_low = now_high - backstep;
        let second = PresentedEvent {
            event_id: id_b,
            payload_digest: payload,
            issued_at: now_low,
        };
        let err = guard.admit(second, now_low);
        prop_assert_eq!(
            &err,
            &Err(ReplayError::ClockRegressed {
                highest_now: now_high,
                now: now_low,
            })
        );
        if let Err(e) = err {
            prop_assert!(e.is_capacity_or_clock_fault());
            prop_assert_eq!(e.as_str(), "clock_regressed");
        }
        prop_assert_eq!(guard.highest_now(), Some(now_high));
    }

    #[test]
    fn ledger_saturation_and_expiry_pruning_recovery(
        capacity in 1_usize..=8_usize,
        t0 in 1_000_u64..=1_000_000_u64,
        max_age in 1_u64..=1_000_u64,
    ) {
        let mut guard = ReplayGuard::new(
            FreshnessWindow {
                max_age,
                max_future_skew: 0,
            },
            capacity,
        );
        for i in 1..=capacity {
            let mut id = [0_u8; 32];
            id[0] = u8::try_from(i).unwrap_or(1);
            let evt = PresentedEvent {
                event_id: id,
                payload_digest: id,
                issued_at: t0,
            };
            prop_assert!(guard.admit(evt, t0).is_ok());
        }
        prop_assert!(guard.is_saturated());
        prop_assert_eq!(guard.remaining_capacity(), 0);
        prop_assert_eq!(guard.capacity(), capacity);

        // Next fresh event at t0 must fail closed with LedgerSaturated.
        let overflow_evt = PresentedEvent {
            event_id: [0xFE_u8; 32],
            payload_digest: [0xFE_u8; 32],
            issued_at: t0,
        };
        let sat = guard.admit(overflow_evt, t0);
        prop_assert_eq!(&sat, &Err(ReplayError::LedgerSaturated { capacity }));
        if let Err(e) = sat {
            prop_assert!(e.is_capacity_or_clock_fault());
            prop_assert_eq!(e.as_str(), "ledger_saturated");
        }

        // Advancing past t0 + max_age prunes expired entries and allows new admission.
        let t1 = t0 + max_age + 1;
        let fresh_after_prune = PresentedEvent {
            event_id: [0xFF_u8; 32],
            payload_digest: [0xFF_u8; 32],
            issued_at: t1,
        };
        prop_assert!(guard.admit(fresh_after_prune, t1).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);
    }
}
