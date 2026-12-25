#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_sync::federation::slices::b03_replay_guard`
//! and `id_sync::receive_budget`.
//!
//! Audited modules:
//! - `pkgs/id/crates/id-sync/src/federation/slices/b03_replay_guard.rs`
//! - `pkgs/id/crates/id-sync/src/receive_budget.rs`
//!
//! Refs #4406.

use id_caps::revocation_freshness::FreshnessRefusal;
use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

fn non_zero_id(seed: u8) -> [u8; 32] {
    let mut id = [seed; 32];
    if id == [0_u8; 32] {
        id[0] = 1;
    }
    id
}

proptest! {
    #[test]
    fn replay_guard_null_event_id_fails_closed_without_mutating_state(
        max_age in 0_u64..10_000_u64,
        max_future_skew in 0_u64..10_000_u64,
        capacity in 0_usize..32_usize,
        issued_at in any::<u64>(),
        now in any::<u64>(),
        payload_byte in any::<u8>(),
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, capacity);
        let ev = PresentedEvent {
            event_id: [0_u8; 32],
            payload_digest: [payload_byte; 32],
            issued_at,
        };
        let res = guard.admit(ev, now);
        prop_assert_eq!(
            res,
            Err(ReplayError::MalformedEnvelope {
                event_id: [0_u8; 32]
            })
        );
        prop_assert_eq!(guard.highest_now(), None);
        prop_assert_eq!(guard.ledger_len(), 0);
        prop_assert_eq!(guard.window(), window);
        prop_assert_eq!(guard.capacity(), capacity);
    }

    #[test]
    fn replay_guard_enforces_at_most_once_binding_and_clock_monotonicity(
        max_age in 1_u64..500_u64,
        max_future_skew in 0_u64..500_u64,
        base_now in 1_000_u64..1_000_000_u64,
        id_byte in 1_u8..=255_u8,
        payload_a in any::<u8>(),
        payload_b in any::<u8>(),
        regress_delta in 1_u64..1_000_u64,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 4);
        let ev_id = non_zero_id(id_byte);
        let first = PresentedEvent {
            event_id: ev_id,
            payload_digest: [payload_a; 32],
            issued_at: base_now,
        };

        let accepted = guard
            .admit(first, base_now)
            .expect("fresh first presentation must be accepted");
        prop_assert_eq!(accepted.event_id, ev_id);
        prop_assert_eq!(accepted.fresh_until, window.fresh_until(base_now));
        prop_assert!(guard.contains(&ev_id));
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert_eq!(guard.remaining_capacity(), 3);
        prop_assert_eq!(guard.highest_now(), Some(base_now));

        // Exact replay while fresh is rejected as Replay.
        let replay = guard.admit(first, base_now);
        prop_assert_eq!(
            replay,
            Err(ReplayError::Replay {
                event_id: ev_id,
                first_seen_at: base_now,
            })
        );

        // Changed payload digest under the same event_id is BindingConflict.
        let alt_payload = if payload_b == payload_a {
            payload_a.wrapping_add(1)
        } else {
            payload_b
        };
        let conflict = PresentedEvent {
            event_id: ev_id,
            payload_digest: [alt_payload; 32],
            issued_at: base_now,
        };
        prop_assert_eq!(
            guard.admit(conflict, base_now),
            Err(ReplayError::BindingConflict {
                event_id: ev_id,
                first_seen_at: base_now,
            })
        );

        // Regressed clock fails closed without mutating highest_now or ledger.
        let earlier = base_now.saturating_sub(regress_delta);
        prop_assert_eq!(
            guard.admit(first, earlier),
            Err(ReplayError::ClockRegressed {
                highest_now: base_now,
                now: earlier,
            })
        );
        prop_assert_eq!(guard.highest_now(), Some(base_now));
        prop_assert_eq!(guard.ledger_len(), 1);
    }

    #[test]
    fn replay_guard_saturation_and_expiry_pruning_recover_cleanly(
        capacity in 1_usize..=8_usize,
        max_age in 1_u64..1_000_u64,
        base_now in 100_u64..100_000_u64,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew: 10,
        };
        let mut guard = ReplayGuard::new(window, capacity);

        for i in 0..capacity {
            let mut id = [0_u8; 32];
            id[0] = u8::try_from(i.saturating_add(1)).unwrap_or(1);
            let ev = PresentedEvent {
                event_id: id,
                payload_digest: [7_u8; 32],
                issued_at: base_now,
            };
            prop_assert!(guard.admit(ev, base_now).is_ok());
        }

        prop_assert!(guard.is_saturated());
        prop_assert_eq!(guard.remaining_capacity(), 0);

        // Next distinct fresh event hits LedgerSaturated without evicting live entries.
        let overflow_ev = PresentedEvent {
            event_id: [0xEE_u8; 32],
            payload_digest: [7_u8; 32],
            issued_at: base_now,
        };
        prop_assert_eq!(
            guard.admit(overflow_ev, base_now),
            Err(ReplayError::LedgerSaturated { capacity })
        );
        prop_assert_eq!(guard.ledger_len(), capacity);

        // Advance past fresh_until: old entries prune and late replay is Expired.
        let after_expiry = window.fresh_until(base_now).saturating_add(1);
        let late_replay = PresentedEvent {
            event_id: {
                let mut id = [0_u8; 32];
                id[0] = 1;
                id
            },
            payload_digest: [7_u8; 32],
            issued_at: base_now,
        };
        prop_assert_eq!(
            guard.admit(late_replay, after_expiry),
            Err(ReplayError::Expired {
                issued_at: base_now,
                now: after_expiry,
                max_age,
            })
        );
        prop_assert_eq!(guard.ledger_len(), 0);
        prop_assert!(!guard.is_saturated());

        // New fresh event at after_expiry is now admitted.
        let fresh_after = PresentedEvent {
            event_id: [0xFF_u8; 32],
            payload_digest: [9_u8; 32],
            issued_at: after_expiry,
        };
        prop_assert!(guard.admit(fresh_after, after_expiry).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);
    }

    #[test]
    fn receive_budget_conservation_precedence_and_metrics(
        init_objs in 0_u64..1_000_u64,
        init_bytes in 0_u64..100_000_u64,
        charges in prop::collection::vec((0_u64..400_u64, 0_u64..40_000_u64), 0..40),
    ) {
        let mut budget = ReceiveBudget::new(init_objs, init_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut spent_objs = 0_u64;
        let mut spent_bytes = 0_u64;
        let mut obj_pauses = 0_u64;
        let mut byte_pauses = 0_u64;

        for (objs, bytes) in charges {
            let before = budget;
            let preflight = budget.check(objs, bytes);
            prop_assert_eq!(budget.can_accept(objs, bytes), preflight.is_ok());
            prop_assert_eq!(budget, before);

            let res = budget.accept_recorded(objs, bytes, &mut metrics);
            prop_assert_eq!(res, preflight);

            match res {
                Ok(()) => {
                    spent_objs = spent_objs.saturating_add(objs);
                    spent_bytes = spent_bytes.saturating_add(bytes);
                }
                Err(ReceivePause::ObjectLimit) => {
                    prop_assert_eq!(budget, before);
                    prop_assert!(objs > before.remaining_objects());
                    obj_pauses = obj_pauses.saturating_add(1);
                }
                Err(ReceivePause::ByteLimit) => {
                    prop_assert_eq!(budget, before);
                    prop_assert!(objs <= before.remaining_objects());
                    prop_assert!(bytes > before.remaining_bytes());
                    byte_pauses = byte_pauses.saturating_add(1);
                }
            }

            prop_assert_eq!(budget.remaining_objects(), init_objs.saturating_sub(spent_objs));
            prop_assert_eq!(budget.remaining_bytes(), init_bytes.saturating_sub(spent_bytes));
            prop_assert_eq!(
                budget.is_exhausted(),
                budget.remaining_objects() == 0 || budget.remaining_bytes() == 0
            );
        }

        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), obj_pauses);
        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), byte_pauses);
        prop_assert_eq!(metrics.total_pauses(), obj_pauses.saturating_add(byte_pauses));
        prop_assert_eq!(metrics.total_freshness_refusals(), 0);
        prop_assert_eq!(metrics.total_events(), metrics.total_pauses());
        prop_assert_eq!(metrics.has_refusals(), metrics.total_events() > 0);
    }

    #[test]
    fn headroom_metrics_freshness_refusals_and_reset(
        ops in prop::collection::vec(0_u8..7_u8, 0..64),
    ) {
        let mut metrics = ReceiveHeadroomMetrics::new();
        let never = FreshnessRefusal::NeverConfirmed;
        let stale = FreshnessRefusal::Stale {
            age_secs: 60,
            max_age_secs: 30,
        };
        let future = FreshnessRefusal::ConfirmedInFuture {
            confirmed_at: 20,
            now: 10,
        };
        let behind = FreshnessRefusal::Behind {
            missing: Vec::new(),
            lagging: Vec::new(),
        };
        let diverged = FreshnessRefusal::Diverged { inputs: Vec::new() };

        for op in &ops {
            match op {
                0 => metrics.record_receive_pause(&ReceivePause::ObjectLimit),
                1 => metrics.record_receive_pause(&ReceivePause::ByteLimit),
                2 => metrics.record_freshness_refusal(&never),
                3 => metrics.record_freshness_refusal(&stale),
                4 => metrics.record_freshness_refusal(&future),
                5 => metrics.record_freshness_refusal(&behind),
                _ => metrics.record_freshness_refusal(&diverged),
            }
        }

        let snap = metrics.snapshot();
        let sum_refusals = snap.freshness_refusal_count(&never)
            + snap.freshness_refusal_count(&stale)
            + snap.freshness_refusal_count(&future)
            + snap.freshness_refusal_count(&behind)
            + snap.freshness_refusal_count(&diverged);
        prop_assert_eq!(snap.total_freshness_refusals(), sum_refusals);
        prop_assert_eq!(
            snap.total_events(),
            snap.total_pauses().saturating_add(snap.total_freshness_refusals())
        );
        prop_assert_eq!(
            snap.total_events(),
            u64::try_from(ops.len()).unwrap_or(u64::MAX)
        );
        prop_assert_eq!(snap.has_refusals(), !ops.is_empty());

        metrics.reset();
        prop_assert_eq!(metrics.total_events(), 0);
        prop_assert!(!metrics.has_refusals());
    }
}

#[test]
fn replay_error_labels_and_fault_classification_cover_all_variants() {
    let cases = [
        (
            ReplayError::MalformedEnvelope {
                event_id: [0_u8; 32],
            },
            "malformed_envelope",
            false,
        ),
        (
            ReplayError::NotYetValid {
                issued_at: 20,
                now: 10,
                max_future_skew: 5,
            },
            "not_yet_valid",
            false,
        ),
        (
            ReplayError::Expired {
                issued_at: 1,
                now: 100,
                max_age: 10,
            },
            "expired",
            false,
        ),
        (
            ReplayError::Replay {
                event_id: [1_u8; 32],
                first_seen_at: 10,
            },
            "replay",
            false,
        ),
        (
            ReplayError::BindingConflict {
                event_id: [1_u8; 32],
                first_seen_at: 10,
            },
            "binding_conflict",
            false,
        ),
        (
            ReplayError::LedgerSaturated { capacity: 4 },
            "ledger_saturated",
            true,
        ),
        (
            ReplayError::ClockRegressed {
                highest_now: 50,
                now: 40,
            },
            "clock_regressed",
            true,
        ),
    ];

    for (err, label, is_fault) in cases {
        assert_eq!(err.as_str(), label);
        assert_eq!(err.is_capacity_or_clock_fault(), is_fault);
        assert!(!err.to_string().is_empty());
    }

    assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
    assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");
}
