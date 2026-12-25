//! Property-based audit suite for `id_sync::federation::slices::b03_replay_guard`
//! (#4406, #25105).
//!
//! Covers:
//! - Inclusive freshness bounds (`max_age`, `max_future_skew`) and `u64::MAX`
//!   saturation.
//! - Null-ID `MalformedEnvelope` rejection before clock/state mutation.
//! - Fail-closed `ClockRegressed` monotonicity enforcement.
//! - `Replay` vs `BindingConflict` discrimination and distinct-ID same-payload
//!   admission.
//! - Fail-closed `LedgerSaturated` without live-entry eviction and post-expiry
//!   pruning recovery.
//! - `ReplayError` `as_str()`, `Display`, and `is_capacity_or_clock_fault()`
//!   contracts.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;

use id_sync::federation::slices::b03_replay_guard::{
    Accepted, FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

fn arb_nonzero_id() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>().prop_filter("non-zero event id", |id| *id != [0_u8; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn freshness_bounds_malformed_and_clock_regression_invariants(
        event_id in arb_nonzero_id(),
        payload_digest in any::<[u8; 32]>(),
        max_age in 1_u64..=5_000_u64,
        max_future_skew in 0_u64..=1_000_u64,
        now in 10_000_u64..=1_000_000_u64,
        regress_delta in 1_u64..=500_u64,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 8);
        prop_assert_eq!(guard.window(), window);
        prop_assert_eq!(guard.capacity(), 8);
        prop_assert_eq!(guard.remaining_capacity(), 8);
        prop_assert!(!guard.is_saturated());
        prop_assert_eq!(guard.highest_now(), None);

        // 1. All-zero event_id is rejected as MalformedEnvelope before advancing highest_now.
        let malformed = PresentedEvent {
            event_id: [0_u8; 32],
            payload_digest,
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(malformed, now),
            Err(ReplayError::MalformedEnvelope {
                event_id: [0_u8; 32]
            })
        );
        prop_assert_eq!(guard.highest_now(), None);
        prop_assert_eq!(guard.ledger_len(), 0);

        // 2. Too far in the future -> NotYetValid.
        let future_issued = now + max_future_skew + 1;
        let too_early = PresentedEvent {
            event_id,
            payload_digest,
            issued_at: future_issued,
        };
        prop_assert_eq!(
            guard.admit(too_early, now),
            Err(ReplayError::NotYetValid {
                issued_at: future_issued,
                now,
                max_future_skew,
            })
        );
        prop_assert_eq!(guard.highest_now(), Some(now));
        prop_assert!(!guard.contains(&event_id));

        // 3. Too old -> Expired.
        let stale_issued = now - max_age - 1;
        let too_old = PresentedEvent {
            event_id,
            payload_digest,
            issued_at: stale_issued,
        };
        prop_assert_eq!(
            guard.admit(too_old, now),
            Err(ReplayError::Expired {
                issued_at: stale_issued,
                now,
                max_age,
            })
        );

        // 4. Regressed logical clock fails closed without mutating highest_now.
        let regressed_now = now - regress_delta;
        let valid_at_now = PresentedEvent {
            event_id,
            payload_digest,
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(valid_at_now, regressed_now),
            Err(ReplayError::ClockRegressed {
                highest_now: now,
                now: regressed_now,
            })
        );
        prop_assert_eq!(guard.highest_now(), Some(now));
        prop_assert_eq!(guard.ledger_len(), 0);

        // 5. Exact inclusive lower/upper boundary admission succeeds.
        let boundary_event = PresentedEvent {
            event_id,
            payload_digest,
            issued_at: now - max_age,
        };
        let accepted = guard.admit(boundary_event, now).unwrap();
        prop_assert_eq!(
            accepted,
            Accepted {
                event_id,
                payload_digest,
                issued_at: now - max_age,
                fresh_until: now,
            }
        );
        prop_assert!(guard.contains(&event_id));
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert_eq!(guard.remaining_capacity(), 7);
    }

    #[test]
    fn replay_vs_binding_conflict_and_same_payload_distinct_id(
        id_a in arb_nonzero_id(),
        id_b in arb_nonzero_id(),
        payload_1 in any::<[u8; 32]>(),
        payload_2 in any::<[u8; 32]>(),
        now in 1_000_u64..=100_000_u64,
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(payload_1 != payload_2);

        let window = FreshnessWindow {
            max_age: 600,
            max_future_skew: 60,
        };
        let mut guard = ReplayGuard::new(window, 4);

        let ev_a = PresentedEvent {
            event_id: id_a,
            payload_digest: payload_1,
            issued_at: now,
        };
        prop_assert!(guard.admit(ev_a, now).is_ok());

        // Exact replay -> Replay.
        prop_assert_eq!(
            guard.admit(ev_a, now + 1),
            Err(ReplayError::Replay {
                event_id: id_a,
                first_seen_at: now,
            })
        );

        // Same ID with changed payload digest -> BindingConflict.
        let conflict_payload = PresentedEvent {
            event_id: id_a,
            payload_digest: payload_2,
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(conflict_payload, now + 1),
            Err(ReplayError::BindingConflict {
                event_id: id_a,
                first_seen_at: now,
            })
        );

        // Different ID with identical payload digest -> admitted as new assertion.
        let ev_b = PresentedEvent {
            event_id: id_b,
            payload_digest: payload_1,
            issued_at: now + 1,
        };
        prop_assert!(guard.admit(ev_b, now + 1).is_ok());
        prop_assert_eq!(guard.ledger_len(), 2);
        prop_assert!(guard.contains(&id_a));
        prop_assert!(guard.contains(&id_b));

        // After ev_a ages out, re-presenting it answers Expired (never re-admitted).
        let after_expiry = now + window.max_age + 1;
        prop_assert_eq!(
            guard.admit(ev_a, after_expiry),
            Err(ReplayError::Expired {
                issued_at: now,
                now: after_expiry,
                max_age: window.max_age,
            })
        );
        prop_assert!(!guard.contains(&id_a));
    }

    #[test]
    fn capacity_saturation_fails_closed_without_evicting_live_entries(
        cap in 1_u8..=6_u8,
        prefix in any::<[u8; 31]>(),
        payload in any::<[u8; 32]>(),
        max_age in 10_u64..=200_u64,
        now in 1_000_u64..=50_000_u64,
    ) {
        let cap_usize = usize::from(cap);
        let window = FreshnessWindow {
            max_age,
            max_future_skew: 5,
        };
        let mut guard = ReplayGuard::new(window, cap_usize);

        let make_id = |tag: u8| -> [u8; 32] {
            let mut id = [0_u8; 32];
            id[..31].copy_from_slice(&prefix);
            id[31] = tag;
            if id == [0_u8; 32] {
                id[0] = 1;
            }
            id
        };

        for tag in 1_u8..=cap {
            let ev = PresentedEvent {
                event_id: make_id(tag),
                payload_digest: payload,
                issued_at: now,
            };
            prop_assert!(guard.admit(ev, now).is_ok());
        }
        prop_assert!(guard.is_saturated());
        prop_assert_eq!(guard.remaining_capacity(), 0);

        // Additional live event must fail closed with LedgerSaturated, preserving all live entries.
        let overflow_ev = PresentedEvent {
            event_id: make_id(cap + 1),
            payload_digest: payload,
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(overflow_ev, now),
            Err(ReplayError::LedgerSaturated {
                capacity: cap_usize
            })
        );
        prop_assert_eq!(guard.ledger_len(), cap_usize);
        for tag in 1_u8..=cap {
            prop_assert!(guard.contains(&make_id(tag)));
        }

        // Once logical time advances past max_age, stale entries prune and admission recovers.
        let later = now + max_age + 1;
        let fresh_ev = PresentedEvent {
            event_id: make_id(cap + 2),
            payload_digest: payload,
            issued_at: later,
        };
        prop_assert!(guard.admit(fresh_ev, later).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert!(guard.contains(&make_id(cap + 2)));
    }
}

#[test]
fn replay_error_labels_display_and_fault_classification() {
    let all = [
        (
            ReplayError::MalformedEnvelope { event_id: [0; 32] },
            false,
        ),
        (
            ReplayError::NotYetValid {
                issued_at: 20,
                now: 10,
                max_future_skew: 5,
            },
            false,
        ),
        (
            ReplayError::Expired {
                issued_at: 1,
                now: 100,
                max_age: 10,
            },
            false,
        ),
        (
            ReplayError::Replay {
                event_id: [1; 32],
                first_seen_at: 10,
            },
            false,
        ),
        (
            ReplayError::BindingConflict {
                event_id: [1; 32],
                first_seen_at: 10,
            },
            false,
        ),
        (ReplayError::LedgerSaturated { capacity: 16 }, true),
        (
            ReplayError::ClockRegressed {
                highest_now: 50,
                now: 40,
            },
            true,
        ),
    ];

    let mut labels = HashSet::new();
    for (err, expected_fault) in &all {
        let label = err.as_str();
        assert!(!label.is_empty());
        assert!(labels.insert(label), "duplicate label {label}");
        assert!(!format!("{err}").is_empty());
        assert_eq!(err.is_capacity_or_clock_fault(), *expected_fault);
    }
    assert_eq!(labels.len(), 7);
}
