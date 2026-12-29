//! Property-based tests for `federation::slices::b03_replay_guard` (B03).
//!
//! Covers null-ID structural rejection, fail-closed clock regression,
//! freshness window past/future skew boundaries, at-most-once replay and
//! binding-conflict detection, content-digest vs assertion-identity
//! separation, and capacity saturation + expiry pruning invariants.
//!
//! ABI drift-audit boundary (`Refs #20792`, `Refs #20785`): this Rust
//! property-test suite exercises in-process B03 replay guard logic
//! (`pkgs/id/crates/id-sync/src/federation/slices/b03_replay_guard.rs`) with
//! zero `extern "C"`, `#[no_mangle]`, or `roc_fx_*` FFI exports; Roc host ABI
//! contracts remain governed by `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc`.

use id_sync::federation::slices::b03_replay_guard::{
    Accepted, Binding, FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

fn nonzero_id(mut id: [u8; 32]) -> [u8; 32] {
    if id == [0u8; 32] {
        id[0] = 1;
    }
    id
}

proptest! {
    #[test]
    fn prop_malformed_zero_event_id_rejected_before_clock_or_freshness(
        max_age in 0u64..=10_000u64,
        max_future_skew in 0u64..=10_000u64,
        capacity in 1usize..=16usize,
        payload_digest in any::<[u8; 32]>(),
        issued_at in any::<u64>(),
        now in 10u64..=1_000_000u64,
        other_id in any::<[u8; 32]>(),
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, capacity);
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

        // Malformed rejection must not advance highest_now, so an earlier
        // valid timestamp still succeeds cleanly.
        let earlier = now - 5;
        let valid_id = nonzero_id(other_id);
        let valid_event = PresentedEvent {
            event_id: valid_id,
            payload_digest,
            issued_at: earlier,
        };
        prop_assert_eq!(
            guard.admit(valid_event, earlier),
            Ok(Accepted {
                event_id: valid_id,
                payload_digest,
                issued_at: earlier,
                fresh_until: window.fresh_until(earlier),
            })
        );
    }

    #[test]
    fn prop_clock_regression_fails_closed_without_mutating_ledger(
        max_age in 0u64..=10_000u64,
        max_future_skew in 0u64..=10_000u64,
        raw_id1 in any::<[u8; 32]>(),
        raw_id2 in any::<[u8; 32]>(),
        payload in any::<[u8; 32]>(),
        now1 in 1u64..=1_000_000u64,
        back in 1u64..=1_000_000u64,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 4);
        let id1 = nonzero_id(raw_id1);
        let id2 = nonzero_id(raw_id2);

        prop_assert!(guard
            .admit(
                PresentedEvent {
                    event_id: id1,
                    payload_digest: payload,
                    issued_at: now1,
                },
                now1,
            )
            .is_ok(), "condition must hold");

        let now2 = now1.saturating_sub(back);
        prop_assume!(now2 < now1);
        prop_assert_eq!(
            guard.admit(
                PresentedEvent {
                    event_id: id2,
                    payload_digest: payload,
                    issued_at: now2,
                },
                now2,
            ),
            Err(ReplayError::ClockRegressed {
                highest_now: now1,
                now: now2,
            })
        );
        prop_assert_eq!(guard.ledger_len(), 1);
    }

    #[test]
    fn prop_freshness_window_not_yet_valid_and_expired_boundaries(
        max_age in 0u64..=10_000u64,
        max_future_skew in 0u64..=10_000u64,
        now in 20_000u64..=1_000_000u64,
        payload in any::<[u8; 32]>(),
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        prop_assert_eq!(window.fresh_until(u64::MAX), u64::MAX);

        let mut guard = ReplayGuard::new(window, 8);
        prop_assert_eq!(guard.window(), window);

        let id_future_ok = [1u8; 32];
        let id_future_bad = [2u8; 32];
        let id_past_ok = [3u8; 32];
        let id_past_bad = [4u8; 32];

        // Exact future skew boundary is inclusive.
        let future_ok = now + max_future_skew;
        prop_assert!(guard
            .admit(
                PresentedEvent {
                    event_id: id_future_ok,
                    payload_digest: payload,
                    issued_at: future_ok,
                },
                now,
            )
            .is_ok(), "condition must hold");

        // One second past future skew is NotYetValid.
        let future_bad = future_ok + 1;
        prop_assert_eq!(
            guard.admit(
                PresentedEvent {
                    event_id: id_future_bad,
                    payload_digest: payload,
                    issued_at: future_bad,
                },
                now,
            ),
            Err(ReplayError::NotYetValid {
                issued_at: future_bad,
                now,
                max_future_skew,
            })
        );

        // Exact max_age boundary is inclusive.
        let past_ok = now - max_age;
        prop_assert!(guard
            .admit(
                PresentedEvent {
                    event_id: id_past_ok,
                    payload_digest: payload,
                    issued_at: past_ok,
                },
                now,
            )
            .is_ok(), "condition must hold");

        // One second older than max_age is Expired.
        let past_bad = past_ok - 1;
        prop_assert_eq!(
            guard.admit(
                PresentedEvent {
                    event_id: id_past_bad,
                    payload_digest: payload,
                    issued_at: past_bad,
                },
                now,
            ),
            Err(ReplayError::Expired {
                issued_at: past_bad,
                now,
                max_age,
            })
        );
        prop_assert_eq!(guard.ledger_len(), 2);
    }

    #[test]
    fn prop_at_most_once_replay_binding_conflict_and_same_payload_distinct_id(
        max_age in 1u64..=10_000u64,
        max_future_skew in 0u64..=10_000u64,
        raw_id1 in any::<[u8; 32]>(),
        payload1 in any::<[u8; 32]>(),
        now in 100u64..=1_000_000u64,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 8);
        let id1 = nonzero_id(raw_id1);
        let mut id2 = id1;
        id2[0] = id2[0].wrapping_add(1);
        let id2 = nonzero_id(id2);
        prop_assume!(id1 != id2);

        let mut payload2 = payload1;
        payload2[0] = payload2[0].wrapping_add(1);

        let e1 = PresentedEvent {
            event_id: id1,
            payload_digest: payload1,
            issued_at: now,
        };
        prop_assert_eq!(
            e1.binding(),
            Binding {
                payload_digest: payload1,
                issued_at: now,
            }
        );

        let accepted = guard.admit(e1, now);
        prop_assert_eq!(
            accepted,
            Ok(Accepted {
                event_id: id1,
                payload_digest: payload1,
                issued_at: now,
                fresh_until: now + max_age,
            })
        );

        // Exact re-presentation is Replay.
        prop_assert_eq!(
            guard.admit(e1, now),
            Err(ReplayError::Replay {
                event_id: id1,
                first_seen_at: now,
            })
        );

        // Reused ID with changed payload is BindingConflict.
        prop_assert_eq!(
            guard.admit(
                PresentedEvent {
                    event_id: id1,
                    payload_digest: payload2,
                    issued_at: now,
                },
                now,
            ),
            Err(ReplayError::BindingConflict {
                event_id: id1,
                first_seen_at: now,
            })
        );

        // Distinct ID carrying identical payload digest is accepted as new.
        prop_assert!(guard
            .admit(
                PresentedEvent {
                    event_id: id2,
                    payload_digest: payload1,
                    issued_at: now,
                },
                now,
            )
            .is_ok(), "condition must hold");
        prop_assert_eq!(guard.ledger_len(), 2);

        // After expiry, re-presenting e1 is Expired (never re-admitted).
        let late = now + max_age + 1;
        prop_assert_eq!(
            guard.admit(e1, late),
            Err(ReplayError::Expired {
                issued_at: now,
                now: late,
                max_age,
            })
        );
        prop_assert_eq!(guard.ledger_len(), 0);
    }

    #[test]
    fn prop_capacity_saturation_fails_closed_until_pruning_frees_slots(
        max_age in 1u64..=1_000u64,
        cap in 0usize..=8usize,
        now in 10u64..=100_000u64,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew: 10,
        };
        let mut guard = ReplayGuard::new(window, cap);

        for idx in 0..cap {
            let tag = u8::try_from(idx + 1).unwrap_or(1);
            let mut id = [0u8; 32];
            id[0] = tag;
            prop_assert!(guard
                .admit(
                    PresentedEvent {
                        event_id: id,
                        payload_digest: [tag; 32],
                        issued_at: now,
                    },
                    now,
                )
                .is_ok(), "condition must hold");
        }
        prop_assert_eq!(guard.ledger_len(), cap);

        // Next distinct event fails closed with LedgerSaturated.
        let overflow_id = [0xEEu8; 32];
        prop_assert_eq!(
            guard.admit(
                PresentedEvent {
                    event_id: overflow_id,
                    payload_digest: [0xEEu8; 32],
                    issued_at: now,
                },
                now,
            ),
            Err(ReplayError::LedgerSaturated { capacity: cap })
        );
        prop_assert_eq!(guard.ledger_len(), cap);

        // Once the previous entries age out, a fresh event is admitted (if cap >= 1).
        if cap >= 1 {
            let later = now + max_age + 1;
            prop_assert!(guard
                .admit(
                    PresentedEvent {
                        event_id: [0xFFu8; 32],
                        payload_digest: [0xFFu8; 32],
                        issued_at: later,
                    },
                    later,
                )
                .is_ok(), "condition must hold");
            prop_assert_eq!(guard.ledger_len(), 1);
        }
    }

    #[test]
    fn prop_error_display_non_empty(
        issued_at in any::<u64>(),
        now in any::<u64>(),
        max_age in any::<u64>(),
        capacity in 0usize..=100usize,
    ) {
        let errors = [
            ReplayError::MalformedEnvelope { event_id: [0u8; 32] },
            ReplayError::NotYetValid {
                issued_at,
                now,
                max_future_skew: max_age,
            },
            ReplayError::Expired {
                issued_at,
                now,
                max_age,
            },
            ReplayError::Replay {
                event_id: [1u8; 32],
                first_seen_at: issued_at,
            },
            ReplayError::BindingConflict {
                event_id: [1u8; 32],
                first_seen_at: issued_at,
            },
            ReplayError::LedgerSaturated { capacity },
            ReplayError::ClockRegressed {
                highest_now: now,
                now: issued_at,
            },
        ];
        for err in errors {
            prop_assert!(!format!("{err}").is_empty(), "condition must hold");
        }
    }
}
