//! Property-based tests for `id_sync::federation::slices::b03_replay_guard`.
//!
//! Covers at-most-once admission, `MalformedEnvelope` rejection of null IDs,
//! `Replay` vs. `BindingConflict` discrimination, distinct-ID same-payload
//! admission, freshness window boundaries (`NotYetValid`/`Expired`), monotonic
//! clock enforcement (`ClockRegressed`), and fail-closed `LedgerSaturated`
//! behavior with expiry pruning.
//!
//! Refs #10206, #9106.

use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

fn non_zero_id(mut id: [u8; 32], fallback: u8) -> [u8; 32] {
    if id == [0_u8; 32] {
        id[0] = fallback.max(1);
    }
    id
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Admitting a valid event records its binding; re-presenting the same
    /// event yields `Replay`, changing its payload digest under the same ID
    /// yields `BindingConflict`, and a distinct ID with the same payload
    /// admits cleanly. Null event IDs are always rejected as malformed.
    #[test]
    fn prop_replay_guard_admission_replay_and_binding_conflict(
        raw_id_a in any::<[u8; 32]>(),
        payload in any::<[u8; 32]>(),
        issued_at in 100_u64..10_000_u64,
        max_age in 10_u64..500_u64,
        max_future_skew in 0_u64..60_u64,
    ) {
        let id_a = non_zero_id(raw_id_a, 1);
        let mut id_b = id_a;
        id_b[0] ^= 0xFF;
        let id_b = non_zero_id(id_b, 2);
        prop_assume!(id_a != id_b);

        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 4);

        let null_event = PresentedEvent {
            event_id: [0_u8; 32],
            payload_digest: payload,
            issued_at,
        };
        prop_assert_eq!(
            guard.admit(null_event, issued_at),
            Err(ReplayError::MalformedEnvelope {
                event_id: [0_u8; 32],
            })
        );
        prop_assert_eq!(guard.ledger_len(), 0);

        let evt_a = PresentedEvent {
            event_id: id_a,
            payload_digest: payload,
            issued_at,
        };
        let accepted = guard
            .admit(evt_a, issued_at)
            .map_err(|err| TestCaseError::fail(format!("first admit failed: {err}")))?;
        prop_assert_eq!(accepted.event_id, id_a);
        prop_assert_eq!(accepted.payload_digest, payload);
        prop_assert_eq!(accepted.fresh_until, window.fresh_until(issued_at));
        prop_assert!(guard.contains(&id_a));
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert_eq!(guard.remaining_capacity(), 3);

        let replay = guard.admit(evt_a, issued_at);
        prop_assert_eq!(
            replay,
            Err(ReplayError::Replay {
                event_id: id_a,
                first_seen_at: issued_at,
            })
        );

        let mut alt_payload = payload;
        alt_payload[0] ^= 0xAA;
        let conflict_evt = PresentedEvent {
            event_id: id_a,
            payload_digest: alt_payload,
            issued_at,
        };
        prop_assert_eq!(
            guard.admit(conflict_evt, issued_at),
            Err(ReplayError::BindingConflict {
                event_id: id_a,
                first_seen_at: issued_at,
            })
        );

        // Same payload under a distinct event ID is a distinct assertion.
        let evt_b = PresentedEvent {
            event_id: id_b,
            payload_digest: payload,
            issued_at,
        };
        prop_assert!(guard.admit(evt_b, issued_at).is_ok());
        prop_assert_eq!(guard.ledger_len(), 2);
    }

    /// Freshness bounds reject too-future (`NotYetValid`) and too-old
    /// (`Expired`) events, regressed logical clocks fail closed
    /// (`ClockRegressed`), and a saturated ledger rejects new admissions until
    /// advancing `now` prunes aged-out entries.
    #[test]
    fn prop_replay_guard_freshness_clock_and_saturation(
        issued_at in 1_000_u64..10_000_u64,
        max_age in 10_u64..200_u64,
        max_future_skew in 1_u64..30_u64,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 1);

        let too_future = PresentedEvent {
            event_id: [1_u8; 32],
            payload_digest: [1_u8; 32],
            issued_at: issued_at + max_future_skew + 1,
        };
        prop_assert_eq!(
            guard.admit(too_future, issued_at),
            Err(ReplayError::NotYetValid {
                issued_at: issued_at + max_future_skew + 1,
                now: issued_at,
                max_future_skew,
            })
        );

        let too_old = PresentedEvent {
            event_id: [2_u8; 32],
            payload_digest: [2_u8; 32],
            issued_at: issued_at - max_age - 1,
        };
        prop_assert_eq!(
            guard.admit(too_old, issued_at),
            Err(ReplayError::Expired {
                issued_at: issued_at - max_age - 1,
                now: issued_at,
                max_age,
            })
        );

        let valid = PresentedEvent {
            event_id: [3_u8; 32],
            payload_digest: [3_u8; 32],
            issued_at,
        };
        prop_assert!(guard.admit(valid, issued_at).is_ok());
        prop_assert!(guard.is_saturated());

        let regressed = guard.admit(
            PresentedEvent {
                event_id: [4_u8; 32],
                payload_digest: [4_u8; 32],
                issued_at: issued_at - 1,
            },
            issued_at - 1,
        );
        prop_assert_eq!(
            regressed,
            Err(ReplayError::ClockRegressed {
                highest_now: issued_at,
                now: issued_at - 1,
            })
        );

        let saturated = guard.admit(
            PresentedEvent {
                event_id: [5_u8; 32],
                payload_digest: [5_u8; 32],
                issued_at,
            },
            issued_at,
        );
        prop_assert_eq!(saturated, Err(ReplayError::LedgerSaturated { capacity: 1 }));

        // Advancing past `fresh_until` prunes the old entry and restores capacity.
        let later = issued_at + max_age + 1;
        let fresh_after_prune = PresentedEvent {
            event_id: [6_u8; 32],
            payload_digest: [6_u8; 32],
            issued_at: later,
        };
        prop_assert!(guard.admit(fresh_after_prune, later).is_ok());
        prop_assert!(!guard.contains(&[3_u8; 32]));
        prop_assert!(guard.contains(&[6_u8; 32]));
    }
}
