//! Property-based audit tests for `federation::slices::b03_replay_guard`
//! (Refs #10206, Refs #4406).
//!
//! Verifies saturating freshness boundaries, malformed all-zero event ID
//! rejection precedence, fail-closed clock regression, freshness window bounds,
//! replay vs. binding conflict classification, capacity saturation and pruning
//! recovery, and error label/fault classification invariants.

use id_sync::federation::slices::b03_replay_guard::{
    Accepted, FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

fn non_zero_id() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>().prop_filter("event_id must be non-zero", |id| !is_zero_id(id))
}

fn is_zero_id(id: &[u8; 32]) -> bool {
    *id == [0u8; 32]
}

fn bumped_id(mut id: [u8; 32], bump: u8) -> [u8; 32] {
    // The all-zero check reads `id` before the mutable borrow of its
    // first byte begins (the in-borrow comparison was E0502).
    let bumped = id.first().copied().unwrap_or(0).wrapping_add(bump);
    let rest_zero = id[1..].iter().all(|byte| *byte == 0);
    if let Some(first) = id.first_mut() {
        *first = bumped;
        if bumped == 0 && rest_zero {
            *first = 1;
        }
    }
    id
}

proptest! {
    #[test]
    fn prop_fresh_until_saturates_at_u64_max(
        issued_at in any::<u64>(),
        max_age in any::<u64>(),
        max_future_skew in any::<u64>(),
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        prop_assert_eq!(window.fresh_until(issued_at), issued_at.saturating_add(max_age));
        prop_assert!(window.fresh_until(issued_at) >= issued_at);
    }

    #[test]
    fn prop_malformed_zero_event_id_rejected_before_clock_or_freshness(
        payload in any::<[u8; 32]>(),
        issued_at in any::<u64>(),
        now in any::<u64>(),
        max_age in 0u64..10_000u64,
        max_future_skew in 0u64..10_000u64,
    ) {
        let mut guard = ReplayGuard::new(
            FreshnessWindow {
                max_age,
                max_future_skew,
            },
            4,
        );
        let evt = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest: payload,
            issued_at,
        };
        prop_assert_eq!(
            guard.admit(evt, now),
            Err(ReplayError::MalformedEnvelope {
                event_id: [0u8; 32],
            })
        );
        prop_assert_eq!(guard.highest_now(), None);
        prop_assert_eq!(guard.ledger_len(), 0);
    }

    #[test]
    fn prop_clock_regression_fails_closed_and_preserves_state(
        id1 in non_zero_id(),
        payload in any::<[u8; 32]>(),
        now in 1u64..100_000u64,
        back in 1u64..100_000u64,
    ) {
        let window = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let mut guard = ReplayGuard::new(window, 4);
        let e1 = PresentedEvent {
            event_id: id1,
            payload_digest: payload,
            issued_at: now,
        };
        prop_assert!(guard.admit(e1, now).is_ok());
        let regressed = now.saturating_sub(back);
        if regressed < now {
            let e2 = PresentedEvent {
                event_id: bumped_id(id1, 1),
                payload_digest: payload,
                issued_at: regressed,
            };
            prop_assert_eq!(
                guard.admit(e2, regressed),
                Err(ReplayError::ClockRegressed {
                    highest_now: now,
                    now: regressed,
                })
            );
            prop_assert_eq!(guard.highest_now(), Some(now));
            prop_assert_eq!(guard.ledger_len(), 1);
            prop_assert!(guard.contains(&id1));
        }
    }

    #[test]
    fn prop_freshness_window_boundaries_not_yet_valid_and_expired(
        id in non_zero_id(),
        payload in any::<[u8; 32]>(),
        now in 1_000u64..50_000u64,
        max_age in 0u64..500u64,
        max_future_skew in 0u64..500u64,
        extra in 1u64..500u64,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 8);

        let too_new = now.saturating_add(max_future_skew).saturating_add(extra);
        let evt_future = PresentedEvent {
            event_id: id,
            payload_digest: payload,
            issued_at: too_new,
        };
        prop_assert_eq!(
            guard.admit(evt_future, now),
            Err(ReplayError::NotYetValid {
                issued_at: too_new,
                now,
                max_future_skew,
            })
        );

        let too_old = now.saturating_sub(max_age).saturating_sub(extra);
        if now > window.fresh_until(too_old) {
            let evt_old = PresentedEvent {
                event_id: id,
                payload_digest: payload,
                issued_at: too_old,
            };
            prop_assert_eq!(
                guard.admit(evt_old, now),
                Err(ReplayError::Expired {
                    issued_at: too_old,
                    now,
                    max_age,
                })
            );
        }

        let boundary_ok = PresentedEvent {
            event_id: id,
            payload_digest: payload,
            issued_at: now.saturating_add(max_future_skew),
        };
        prop_assert_eq!(
            guard.admit(boundary_ok, now),
            Ok(Accepted {
                event_id: id,
                payload_digest: payload,
                issued_at: boundary_ok.issued_at,
                fresh_until: window.fresh_until(boundary_ok.issued_at),
            })
        );
    }

    #[test]
    fn prop_replay_vs_binding_conflict_and_distinct_id_same_payload(
        id1 in non_zero_id(),
        payload in any::<[u8; 32]>(),
        now in 100u64..50_000u64,
    ) {
        let window = FreshnessWindow {
            max_age: 100,
            max_future_skew: 10,
        };
        let mut guard = ReplayGuard::new(window, 4);
        let e1 = PresentedEvent {
            event_id: id1,
            payload_digest: payload,
            issued_at: now,
        };
        prop_assert!(guard.admit(e1, now).is_ok());

        prop_assert_eq!(
            guard.admit(e1, now),
            Err(ReplayError::Replay {
                event_id: id1,
                first_seen_at: now,
            })
        );

        let mut alt_payload = payload;
        if let Some(b) = alt_payload.first_mut() {
            *b ^= 0xFF;
        }
        let conflicting = PresentedEvent {
            event_id: id1,
            payload_digest: alt_payload,
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(conflicting, now),
            Err(ReplayError::BindingConflict {
                event_id: id1,
                first_seen_at: now,
            })
        );

        let id2 = bumped_id(id1, 1);
        let distinct = PresentedEvent {
            event_id: id2,
            payload_digest: payload,
            issued_at: now,
        };
        prop_assert!(guard.admit(distinct, now).is_ok());
        prop_assert_eq!(guard.ledger_len(), 2);
    }

    #[test]
    fn prop_capacity_saturation_and_pruning_recovery(
        id1 in non_zero_id(),
        payload in any::<[u8; 32]>(),
        t0 in 0u64..10_000u64,
        max_age in 1u64..1_000u64,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew: 0,
        };
        let mut guard = ReplayGuard::new(window, 1);
        let e1 = PresentedEvent {
            event_id: id1,
            payload_digest: payload,
            issued_at: t0,
        };
        prop_assert!(guard.admit(e1, t0).is_ok());
        prop_assert!(guard.is_saturated());
        prop_assert_eq!(guard.remaining_capacity(), 0);

        let id2 = bumped_id(id1, 1);
        let e2 = PresentedEvent {
            event_id: id2,
            payload_digest: payload,
            issued_at: t0,
        };
        prop_assert_eq!(
            guard.admit(e2, t0),
            Err(ReplayError::LedgerSaturated { capacity: 1 })
        );

        let after_expiry = window.fresh_until(t0).saturating_add(1);
        let e3 = PresentedEvent {
            event_id: id2,
            payload_digest: payload,
            issued_at: after_expiry,
        };
        prop_assert!(guard.admit(e3, after_expiry).is_ok());
        prop_assert!(!guard.contains(&id1));
        prop_assert!(guard.contains(&id2));
        prop_assert_eq!(guard.ledger_len(), 1);
    }

    #[test]
    fn prop_replay_error_labels_and_fault_classification(
        id in any::<[u8; 32]>(),
        a in any::<u64>(),
        b in any::<u64>(),
        c in any::<u64>(),
        cap in 0usize..1_000usize,
    ) {
        let cases = [
            (ReplayError::MalformedEnvelope { event_id: id }, "malformed_envelope", false),
            (
                ReplayError::NotYetValid {
                    issued_at: a,
                    now: b,
                    max_future_skew: c,
                },
                "not_yet_valid",
                false,
            ),
            (
                ReplayError::Expired {
                    issued_at: a,
                    now: b,
                    max_age: c,
                },
                "expired",
                false,
            ),
            (
                ReplayError::Replay {
                    event_id: id,
                    first_seen_at: a,
                },
                "replay",
                false,
            ),
            (
                ReplayError::BindingConflict {
                    event_id: id,
                    first_seen_at: a,
                },
                "binding_conflict",
                false,
            ),
            (ReplayError::LedgerSaturated { capacity: cap }, "ledger_saturated", true),
            (
                ReplayError::ClockRegressed {
                    highest_now: a,
                    now: b,
                },
                "clock_regressed",
                true,
            ),
        ];
        for (err, label, is_fault) in cases {
            prop_assert_eq!(err.as_str(), label);
            prop_assert_eq!(err.is_capacity_or_clock_fault(), is_fault);
            let formatted = format!("{err}");
            prop_assert!(!formatted.is_empty());
            prop_assert!(formatted.is_ascii());
        }
    }
}
