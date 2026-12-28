//! Property-based and boundary tests for `federation::slices::b03_replay_guard`.
//!
//! Verifies freshness window saturation, monotonic clock enforcement,
//! malformed all-zero event rejection, exact replay vs. binding conflict
//! discrimination, capacity saturation, expiry pruning recovery, and error
//! classification invariants.

use id_sync::federation::slices::b03_replay_guard::{
    EventId, FreshnessWindow, LogicalTime, PayloadId, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

fn nonzero_event_id_strategy() -> impl Strategy<Value = EventId> {
    any::<EventId>().prop_filter("event_id must be non-zero", |id| *id != [0u8; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn fresh_until_saturates_without_overflow(
        issued_at in any::<LogicalTime>(),
        max_age in any::<LogicalTime>(),
        max_future_skew in any::<LogicalTime>(),
    ) {
        let window = FreshnessWindow { max_age, max_future_skew };
        let expected = issued_at.saturating_add(max_age);
        prop_assert_eq!(window.fresh_until(issued_at), expected);
        prop_assert!(window.fresh_until(issued_at) >= issued_at);
    }

    #[test]
    fn valid_event_within_window_is_admitted_and_replay_rejected(
        event_id in nonzero_event_id_strategy(),
        payload_digest in any::<PayloadId>(),
        base_time in 0u64..1_000_000u64,
        max_age in 0u64..10_000u64,
        max_future_skew in 0u64..10_000u64,
        age_offset in 0u64..10_000u64,
        capacity in 1usize..16usize,
    ) {
        let window = FreshnessWindow { max_age, max_future_skew };
        let mut guard = ReplayGuard::new(window, capacity);
        let issued_at = base_time;
        let now = base_time.saturating_add(age_offset.min(max_age));
        let event = PresentedEvent { event_id, payload_digest, issued_at };

        let admitted = guard.admit(event, now);
        prop_assert!(admitted.is_ok());
        if let Ok(accepted) = admitted {
            prop_assert_eq!(accepted.event_id, event_id);
            prop_assert_eq!(accepted.payload_digest, payload_digest);
            prop_assert_eq!(accepted.issued_at, issued_at);
            prop_assert_eq!(accepted.fresh_until, window.fresh_until(issued_at));
        }

        prop_assert_eq!(guard.window(), window);
        prop_assert_eq!(guard.capacity(), capacity);
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert_eq!(guard.remaining_capacity(), capacity.saturating_sub(1));
        prop_assert_eq!(guard.highest_now(), Some(now));
        prop_assert!(guard.contains(&event_id));

        let replay = guard.admit(event, now);
        prop_assert_eq!(
            replay,
            Err(ReplayError::Replay {
                event_id,
                first_seen_at: issued_at,
            })
        );
        prop_assert_eq!(guard.ledger_len(), 1);
    }

    #[test]
    fn binding_conflict_detected_on_payload_or_timestamp_mutation(
        event_id in nonzero_event_id_strategy(),
        digest_a in any::<PayloadId>(),
        digest_b in any::<PayloadId>(),
        base_time in 100u64..1_000_000u64,
        max_age in 10u64..10_000u64,
        max_future_skew in 10u64..10_000u64,
    ) {
        prop_assume!(digest_a != digest_b);
        let window = FreshnessWindow { max_age, max_future_skew };
        let mut guard = ReplayGuard::new(window, 4);

        let first = PresentedEvent {
            event_id,
            payload_digest: digest_a,
            issued_at: base_time,
        };
        prop_assert!(guard.admit(first, base_time).is_ok());

        let tampered_payload = PresentedEvent {
            event_id,
            payload_digest: digest_b,
            issued_at: base_time,
        };
        prop_assert_eq!(
            guard.admit(tampered_payload, base_time),
            Err(ReplayError::BindingConflict {
                event_id,
                first_seen_at: base_time,
            })
        );

        let tampered_time = PresentedEvent {
            event_id,
            payload_digest: digest_a,
            issued_at: base_time.saturating_add(1),
        };
        prop_assert_eq!(
            guard.admit(tampered_time, base_time.saturating_add(1)),
            Err(ReplayError::BindingConflict {
                event_id,
                first_seen_at: base_time,
            })
        );
    }

    #[test]
    fn malformed_zero_event_rejected_without_mutating_state(
        payload_digest in any::<PayloadId>(),
        issued_at in any::<LogicalTime>(),
        now in any::<LogicalTime>(),
        max_age in 0u64..1_000u64,
        max_future_skew in 0u64..1_000u64,
    ) {
        let window = FreshnessWindow { max_age, max_future_skew };
        let mut guard = ReplayGuard::new(window, 4);
        let zero_event = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest,
            issued_at,
        };
        prop_assert_eq!(
            guard.admit(zero_event, now),
            Err(ReplayError::MalformedEnvelope { event_id: [0u8; 32] })
        );
        prop_assert_eq!(guard.ledger_len(), 0);
        prop_assert_eq!(guard.highest_now(), None);
    }

    #[test]
    fn clock_regression_rejected_and_preserves_highest_now(
        event_a in nonzero_event_id_strategy(),
        event_b in nonzero_event_id_strategy(),
        digest in any::<PayloadId>(),
        now_high in 1u64..1_000_000u64,
        delta in 1u64..1_000u64,
    ) {
        prop_assume!(event_a != event_b);
        let now_low = now_high.saturating_sub(delta.min(now_high));
        prop_assume!(now_low < now_high);

        let window = FreshnessWindow {
            max_age: 10_000,
            max_future_skew: 10_000,
        };
        let mut guard = ReplayGuard::new(window, 8);

        let first = PresentedEvent {
            event_id: event_a,
            payload_digest: digest,
            issued_at: now_high,
        };
        prop_assert!(guard.admit(first, now_high).is_ok());

        let second = PresentedEvent {
            event_id: event_b,
            payload_digest: digest,
            issued_at: now_low,
        };
        let res = guard.admit(second, now_low);
        prop_assert_eq!(
            &res,
            &Err(ReplayError::ClockRegressed {
                highest_now: now_high,
                now: now_low,
            })
        );
        if let Err(err) = res {
            prop_assert!(err.is_capacity_or_clock_fault());
        }
        prop_assert_eq!(guard.highest_now(), Some(now_high));
        prop_assert_eq!(guard.ledger_len(), 1);
    }

    #[test]
    fn future_skew_and_expiry_boundaries_are_enforced(
        event_a in nonzero_event_id_strategy(),
        event_b in nonzero_event_id_strategy(),
        digest in any::<PayloadId>(),
        now in 10_000u64..1_000_000u64,
        max_age in 0u64..5_000u64,
        max_future_skew in 0u64..5_000u64,
    ) {
        prop_assume!(event_a != event_b);
        let window = FreshnessWindow { max_age, max_future_skew };
        let mut guard = ReplayGuard::new(window, 4);

        let too_future = PresentedEvent {
            event_id: event_a,
            payload_digest: digest,
            issued_at: now.saturating_add(max_future_skew).saturating_add(1),
        };
        prop_assert_eq!(
            guard.admit(too_future, now),
            Err(ReplayError::NotYetValid {
                issued_at: too_future.issued_at,
                now,
                max_future_skew,
            })
        );

        let too_old = PresentedEvent {
            event_id: event_b,
            payload_digest: digest,
            issued_at: now.saturating_sub(max_age).saturating_sub(1),
        };
        prop_assert_eq!(
            guard.admit(too_old, now),
            Err(ReplayError::Expired {
                issued_at: too_old.issued_at,
                now,
                max_age,
            })
        );
        prop_assert_eq!(guard.ledger_len(), 0);
    }

    #[test]
    fn saturation_recovers_after_expiry_pruning(
        id1 in nonzero_event_id_strategy(),
        id2 in nonzero_event_id_strategy(),
        id3 in nonzero_event_id_strategy(),
        digest in any::<PayloadId>(),
        t0 in 100u64..500_000u64,
        max_age in 1u64..5_000u64,
    ) {
        prop_assume!(id1 != id2 && id2 != id3 && id1 != id3);
        let window = FreshnessWindow { max_age, max_future_skew: 100 };
        let mut guard = ReplayGuard::new(window, 1);

        let e1 = PresentedEvent { event_id: id1, payload_digest: digest, issued_at: t0 };
        prop_assert!(guard.admit(e1, t0).is_ok());
        prop_assert!(guard.is_saturated());
        prop_assert_eq!(guard.remaining_capacity(), 0);

        let e2 = PresentedEvent { event_id: id2, payload_digest: digest, issued_at: t0 };
        let sat = guard.admit(e2, t0);
        prop_assert_eq!(&sat, &Err(ReplayError::LedgerSaturated { capacity: 1 }));
        if let Err(err) = sat {
            prop_assert!(err.is_capacity_or_clock_fault());
        }

        let t_after = t0.saturating_add(max_age).saturating_add(1);
        let e3 = PresentedEvent { event_id: id3, payload_digest: digest, issued_at: t_after };
        prop_assert!(guard.admit(e3, t_after).is_ok());
        prop_assert!(!guard.contains(&id1));
        prop_assert!(guard.contains(&id3));
        prop_assert_eq!(guard.ledger_len(), 1);
    }
}

#[test]
fn zero_capacity_guard_is_immediately_saturated() {
    let window = FreshnessWindow {
        max_age: 60,
        max_future_skew: 5,
    };
    let mut guard = ReplayGuard::new(window, 0);
    assert!(guard.is_saturated());
    assert_eq!(guard.remaining_capacity(), 0);

    let ev = PresentedEvent {
        event_id: [1u8; 32],
        payload_digest: [2u8; 32],
        issued_at: 100,
    };
    assert_eq!(
        guard.admit(ev, 100),
        Err(ReplayError::LedgerSaturated { capacity: 0 })
    );
}

#[test]
fn replay_error_labels_display_and_fault_classification() {
    let variants = [
        (
            ReplayError::MalformedEnvelope {
                event_id: [0u8; 32],
            },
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
                issued_at: 10,
                now: 100,
                max_age: 50,
            },
            false,
        ),
        (
            ReplayError::Replay {
                event_id: [1u8; 32],
                first_seen_at: 10,
            },
            false,
        ),
        (
            ReplayError::BindingConflict {
                event_id: [1u8; 32],
                first_seen_at: 10,
            },
            false,
        ),
        (ReplayError::LedgerSaturated { capacity: 4 }, true),
        (
            ReplayError::ClockRegressed {
                highest_now: 50,
                now: 40,
            },
            true,
        ),
    ];

    for (err, expected_fault) in variants {
        assert!(!err.as_str().is_empty());
        assert!(!err.to_string().is_empty());
        assert_eq!(err.is_capacity_or_clock_fault(), expected_fault);
    }
}
