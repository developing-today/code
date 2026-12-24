//! Property-based audit tests for `b03_replay_guard` and `b09_anti_entropy`.
//!
//! Crate Audit 1A (`id-sync`) — `2026-12-24T19:08:19Z` (producer-complete, statically audited).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use id_sync::federation::slices::b09_anti_entropy::{
    Inventory, divergence, diverged_objects, object_digest,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn b03_freshness_window_saturates_at_u64_max_without_overflow(
        issued_at in any::<u64>(),
        max_age in any::<u64>(),
        max_future_skew in any::<u64>(),
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let until = window.fresh_until(issued_at);
        prop_assert_eq!(until, issued_at.saturating_add(max_age));
        prop_assert!(until >= issued_at);
        prop_assert!(until >= max_age);
    }

    #[test]
    fn b03_replay_guard_rejects_null_id_replay_conflict_and_clock_regression(
        event_id in any::<[u8; 32]>(),
        payload_a in any::<[u8; 32]>(),
        payload_b in any::<[u8; 32]>(),
        now in 1_000u64..100_000,
        max_age in 10u64..1_000,
        max_future_skew in 0u64..500,
        delta_back in 1u64..1_000,
    ) {
        prop_assume!(event_id != [0u8; 32]);
        prop_assume!(payload_a != payload_b);

        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 4);

        // All-zero event_id is always rejected as MalformedEnvelope.
        let malformed = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest: payload_a,
            issued_at: now,
        };
        let malformed_err = guard.admit(malformed, now).unwrap_err();
        prop_assert_eq!(malformed_err.as_str(), "malformed_envelope");
        prop_assert!(!malformed_err.is_capacity_or_clock_fault());
        prop_assert_eq!(guard.ledger_len(), 0);

        // First fresh admission succeeds and binds payload_a.
        let ev = PresentedEvent {
            event_id,
            payload_digest: payload_a,
            issued_at: now,
        };
        let accepted = guard.admit(ev, now).expect("first admission succeeds");
        prop_assert_eq!(accepted.event_id, event_id);
        prop_assert_eq!(accepted.payload_digest, payload_a);
        prop_assert_eq!(accepted.fresh_until, window.fresh_until(now));
        prop_assert!(guard.contains(&event_id));
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert_eq!(guard.remaining_capacity(), 3);
        prop_assert_eq!(guard.highest_now(), Some(now));

        // Exact replay fails with Replay.
        let replay_err = guard.admit(ev, now).unwrap_err();
        prop_assert_eq!(
            replay_err,
            ReplayError::Replay {
                event_id,
                first_seen_at: now,
            }
        );
        prop_assert_eq!(replay_err.as_str(), "replay");

        // Reusing event_id with a different payload digest fails with BindingConflict.
        let conflict = PresentedEvent {
            event_id,
            payload_digest: payload_b,
            issued_at: now,
        };
        let conflict_err = guard.admit(conflict, now).unwrap_err();
        prop_assert_eq!(
            conflict_err,
            ReplayError::BindingConflict {
                event_id,
                first_seen_at: now,
            }
        );
        prop_assert_eq!(conflict_err.as_str(), "binding_conflict");

        // Regressing logical time fails closed with ClockRegressed.
        let past_now = now.saturating_sub(delta_back);
        if past_now < now {
            let clock_err = guard.admit(ev, past_now).unwrap_err();
            prop_assert_eq!(
                clock_err,
                ReplayError::ClockRegressed {
                    highest_now: now,
                    now: past_now,
                }
            );
            prop_assert!(clock_err.is_capacity_or_clock_fault());
        }
    }

    #[test]
    fn b03_replay_guard_capacity_saturation_and_expiry_pruning(
        ids in prop::collection::hash_set(any::<[u8; 32]>(), 3..6),
        payload in any::<[u8; 32]>(),
        now in 1_000u64..50_000,
        max_age in 5u64..500,
    ) {
        let non_zero: Vec<[u8; 32]> = ids.into_iter().filter(|id| *id != [0u8; 32]).collect();
        prop_assume!(non_zero.len() >= 3);

        let window = FreshnessWindow {
            max_age,
            max_future_skew: 0,
        };
        let mut guard = ReplayGuard::new(window, 2);

        for id in &non_zero[..2] {
            guard
                .admit(
                    PresentedEvent {
                        event_id: *id,
                        payload_digest: payload,
                        issued_at: now,
                    },
                    now,
                )
                .expect("admit within capacity");
        }
        prop_assert!(guard.is_saturated());
        prop_assert_eq!(guard.remaining_capacity(), 0);

        // Third distinct fresh event while full returns LedgerSaturated.
        let sat_err = guard
            .admit(
                PresentedEvent {
                    event_id: non_zero[2],
                    payload_digest: payload,
                    issued_at: now,
                },
                now,
            )
            .unwrap_err();
        prop_assert_eq!(sat_err, ReplayError::LedgerSaturated { capacity: 2 });
        prop_assert!(sat_err.is_capacity_or_clock_fault());

        // Once the first two expire, advancing now prunes them and allows admission.
        let later = now.saturating_add(max_age).saturating_add(1);
        let ok = guard
            .admit(
                PresentedEvent {
                    event_id: non_zero[2],
                    payload_digest: payload,
                    issued_at: later,
                },
                later,
            )
            .expect("admit after expiry pruning");
        prop_assert_eq!(ok.event_id, non_zero[2]);
        prop_assert_eq!(guard.ledger_len(), 1);
    }

    #[test]
    fn b09_inventory_digest_order_invariance_and_divergence_symmetry(
        obj_a in any::<[u8; 32]>(),
        obj_b in any::<[u8; 32]>(),
        vers_a1 in prop::collection::vec(any::<[u8; 32]>(), 0..6),
        vers_a2 in prop::collection::vec(any::<[u8; 32]>(), 0..6),
        vers_b in prop::collection::vec(any::<[u8; 32]>(), 0..4),
    ) {
        prop_assume!(obj_a != obj_b);

        // CRDT set-order invariance: reversed insertion order yields identical object_digest.
        let set_fwd: BTreeSet<[u8; 32]> = vers_a1.iter().copied().collect();
        let set_rev: BTreeSet<[u8; 32]> = vers_a1.iter().rev().copied().collect();
        prop_assert_eq!(object_digest(&obj_a, &set_fwd), object_digest(&obj_a, &set_rev));

        let mut left_map = BTreeMap::new();
        left_map.insert(obj_a, set_fwd.clone());
        let set_b: BTreeSet<[u8; 32]> = vers_b.iter().copied().collect();
        if !set_b.is_empty() {
            left_map.insert(obj_b, set_b.clone());
        }

        let mut right_map = BTreeMap::new();
        let set_a2: BTreeSet<[u8; 32]> = vers_a2.iter().copied().collect();
        right_map.insert(obj_a, set_a2.clone());

        let inv_left = Inventory::from_object_versions(left_map);
        let inv_right = Inventory::from_object_versions(right_map);

        // Self-divergence is always empty.
        prop_assert!(divergence(&inv_left, &inv_left).is_empty());
        prop_assert!(diverged_objects(&inv_left.summary(), &inv_left.summary()).is_empty());

        // Anti-symmetry of divergence(left, right) vs divergence(right, left).
        let lr = divergence(&inv_left, &inv_right);
        let rl = divergence(&inv_right, &inv_left);
        prop_assert_eq!(lr.len(), rl.len());
        for (d_lr, d_rl) in lr.iter().zip(rl.iter()) {
            prop_assert_eq!(d_lr.object_id, d_rl.object_id);
            prop_assert_eq!(&d_lr.missing_local, &d_rl.missing_remote);
            prop_assert_eq!(&d_lr.missing_remote, &d_rl.missing_local);
            prop_assert_eq!(d_lr.missing_count(), d_rl.missing_count());
            prop_assert_eq!(d_lr.is_symmetric(), d_rl.is_symmetric());
        }
    }
}
