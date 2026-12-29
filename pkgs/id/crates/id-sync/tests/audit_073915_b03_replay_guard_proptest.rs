//! Property-based tests for `federation::slices::b03_replay_guard`
//! (Run 147 audit, Refs #10206, #9106, #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[allow(dead_code)]
#[path = "../src/federation/slices/b03_replay_guard.rs"]
mod b03;

use b03::{Accepted, FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard};
use proptest::prelude::*;

fn arb_nonzero_id() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>().prop_filter("event_id must be non-zero", |id| *id != [0_u8; 32])
}

proptest! {
    #[test]
    fn at_most_once_admission_and_distinct_id_same_payload_allowed(
        id_a in arb_nonzero_id(),
        id_b in arb_nonzero_id(),
        payload in any::<[u8; 32]>(),
        xor_mask in 1_u8..=u8::MAX,
        max_age in 1_u64..10_000,
        max_future_skew in 0_u64..1_000,
        now in 10_000_u64..1_000_000,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 4);
        prop_assert_eq!(guard.window(), window);

        let evt_a = PresentedEvent {
            event_id: id_a,
            payload_digest: payload,
            issued_at: now,
        };
        let accepted = guard.admit(evt_a, now).unwrap();
        prop_assert_eq!(
            accepted,
            Accepted {
                event_id: id_a,
                payload_digest: payload,
                issued_at: now,
                fresh_until: window.fresh_until(now),
            }
        );
        prop_assert!(guard.contains(&id_a));
        prop_assert_eq!(guard.ledger_len(), 1);

        // Exact re-presentation is Replay.
        prop_assert_eq!(
            guard.admit(evt_a, now),
            Err(ReplayError::Replay {
                event_id: id_a,
                first_seen_at: now,
            })
        );

        // Same event_id with altered payload digest is BindingConflict.
        let mut alt_payload = payload;
        alt_payload[0] ^= xor_mask;
        let conflict = PresentedEvent {
            event_id: id_a,
            payload_digest: alt_payload,
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(conflict, now),
            Err(ReplayError::BindingConflict {
                event_id: id_a,
                first_seen_at: now,
            })
        );

        // Distinct non-zero event_id with identical payload digest is accepted.
        if id_b != id_a {
            let evt_b = PresentedEvent {
                event_id: id_b,
                payload_digest: payload,
                issued_at: now,
            };
            prop_assert!(guard.admit(evt_b, now).is_ok());
            prop_assert_eq!(guard.ledger_len(), 2);
        }
    }

    #[test]
    fn freshness_boundaries_and_precedence_over_replay(
        id_a in arb_nonzero_id(),
        id_b in arb_nonzero_id(),
        payload in any::<[u8; 32]>(),
        max_age in 1_u64..10_000,
        max_future_skew in 0_u64..1_000,
        now in 20_000_u64..1_000_000,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 4);

        // Beyond max_future_skew is NotYetValid.
        let too_future = PresentedEvent {
            event_id: id_a,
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

        // Exactly at max_future_skew is admitted.
        let edge_future = PresentedEvent {
            event_id: id_a,
            payload_digest: payload,
            issued_at: now + max_future_skew,
        };
        prop_assert!(guard.admit(edge_future, now).is_ok());

        // At exact fresh_until boundary, re-presentation is still Replay.
        let edge_now = window.fresh_until(edge_future.issued_at);
        prop_assert_eq!(
            guard.admit(edge_future, edge_now),
            Err(ReplayError::Replay {
                event_id: id_a,
                first_seen_at: edge_future.issued_at,
            })
        );

        // One tick past fresh_until: pruned and answered as Expired (never re-admitted).
        let expired_now = edge_now + 1;
        prop_assert_eq!(
            guard.admit(edge_future, expired_now),
            Err(ReplayError::Expired {
                issued_at: edge_future.issued_at,
                now: expired_now,
                max_age,
            })
        );
        prop_assert!(!guard.contains(&id_a));

        // Fresh event at expired_now still succeeds.
        if id_b != id_a {
            let fresh_b = PresentedEvent {
                event_id: id_b,
                payload_digest: payload,
                issued_at: expired_now,
            };
            prop_assert!(guard.admit(fresh_b, expired_now).is_ok());
        }
    }

    #[test]
    fn malformed_zero_id_and_clock_regression_fail_closed(
        id in arb_nonzero_id(),
        payload in any::<[u8; 32]>(),
        now in 100_u64..1_000_000,
        back_step in 1_u64..100,
    ) {
        let window = FreshnessWindow {
            max_age: 600,
            max_future_skew: 60,
        };
        let mut guard = ReplayGuard::new(window, 4);

        // Malformed all-zero event_id is rejected before touching highest_now.
        let malformed = PresentedEvent {
            event_id: [0_u8; 32],
            payload_digest: payload,
            issued_at: now,
        };
        let err = guard.admit(malformed, now).unwrap_err();
        prop_assert_eq!(&err, &ReplayError::MalformedEnvelope { event_id: [0_u8; 32] });
        prop_assert_eq!(err.as_str(), "malformed_envelope");
        prop_assert!(!err.is_capacity_or_clock_fault());
        prop_assert_eq!(guard.highest_now(), None);

        // Admit a valid event to anchor highest_now.
        let valid = PresentedEvent {
            event_id: id,
            payload_digest: payload,
            issued_at: now,
        };
        prop_assert!(guard.admit(valid, now).is_ok());
        prop_assert_eq!(guard.highest_now(), Some(now));

        // Regressed clock fails closed without mutating highest_now or ledger.
        let regressed = guard.admit(valid, now - back_step).unwrap_err();
        prop_assert_eq!(&regressed, &ReplayError::ClockRegressed {
                highest_now: now,
                now: now - back_step,
            });
        prop_assert_eq!(regressed.as_str(), "clock_regressed");
        prop_assert!(regressed.is_capacity_or_clock_fault());
        prop_assert_eq!(guard.highest_now(), Some(now));
        prop_assert_eq!(guard.ledger_len(), 1);
    }

    #[test]
    fn capacity_saturation_fails_closed_and_recovers_after_prune(
        capacity in 1_usize..=6,
        max_age in 1_u64..1_000,
        now in 1_000_u64..500_000,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew: 10,
        };
        let mut guard = ReplayGuard::new(window, capacity);
        prop_assert_eq!(guard.capacity(), capacity);
        prop_assert_eq!(guard.remaining_capacity(), capacity);
        prop_assert!(!guard.is_saturated());

        for idx in 1..=capacity {
            let b = u8::try_from(idx).unwrap();
            let evt = PresentedEvent {
                event_id: [b; 32],
                payload_digest: [b; 32],
                issued_at: now,
            };
            prop_assert!(guard.admit(evt, now).is_ok());
            prop_assert_eq!(guard.ledger_len(), idx);
            prop_assert_eq!(guard.remaining_capacity(), capacity - idx);
        }

        prop_assert!(guard.is_saturated());

        // Saturated guard refuses a new fresh event without evicting live entries.
        let overflow_evt = PresentedEvent {
            event_id: [0xFE; 32],
            payload_digest: [0xFE; 32],
            issued_at: now,
        };
        let sat = guard.admit(overflow_evt, now).unwrap_err();
        prop_assert_eq!(&sat, &ReplayError::LedgerSaturated { capacity });
        prop_assert_eq!(sat.as_str(), "ledger_saturated");
        prop_assert!(sat.is_capacity_or_clock_fault());
        prop_assert_eq!(guard.ledger_len(), capacity);

        // Advancing past fresh_until prunes all aged entries and admits a fresh event.
        let later = now + max_age + 1;
        let fresh_after = PresentedEvent {
            event_id: [0xFF; 32],
            payload_digest: [0xFF; 32],
            issued_at: later,
        };
        prop_assert!(guard.admit(fresh_after, later).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert!(guard.contains(&[0xFF; 32]));
    }

    #[test]
    fn display_and_label_invariants_hold_for_all_error_variants(
        id in any::<[u8; 32]>(),
        t1 in any::<u64>(),
        t2 in any::<u64>(),
        t3 in any::<u64>(),
        cap in any::<usize>(),
    ) {
        let cases: [(ReplayError, &str, bool); 7] = [
            (ReplayError::MalformedEnvelope { event_id: id }, "malformed_envelope", false),
            (
                ReplayError::NotYetValid {
                    issued_at: t1,
                    now: t2,
                    max_future_skew: t3,
                },
                "not_yet_valid",
                false,
            ),
            (
                ReplayError::Expired {
                    issued_at: t1,
                    now: t2,
                    max_age: t3,
                },
                "expired",
                false,
            ),
            (
                ReplayError::Replay {
                    event_id: id,
                    first_seen_at: t1,
                },
                "replay",
                false,
            ),
            (
                ReplayError::BindingConflict {
                    event_id: id,
                    first_seen_at: t1,
                },
                "binding_conflict",
                false,
            ),
            (ReplayError::LedgerSaturated { capacity: cap }, "ledger_saturated", true),
            (
                ReplayError::ClockRegressed {
                    highest_now: t1,
                    now: t2,
                },
                "clock_regressed",
                true,
            ),
        ];

        for (err, label, is_fault) in cases {
            prop_assert_eq!(err.as_str(), label);
            prop_assert_eq!(err.is_capacity_or_clock_fault(), is_fault);
            prop_assert!(!format!("{err}").is_empty(), "expected the asserted condition to hold");
        }
    }
}
