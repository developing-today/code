//! Run 36 property-based tests for `federation::slices::b03_replay_guard`
//! and `federation::slices::b09_anti_entropy` (Refs #4406).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use id_sync::federation::slices::b09_anti_entropy::{
    Exchange, Inventory, ObjectDivergence, Offer, Transfer, diverged_objects, divergence,
    object_digest,
};
use proptest::prelude::*;

fn arb_nonzero_id() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>().prop_filter("event_id must be non-zero", |id| *id != [0u8; 32])
}

fn arb_inventory() -> impl Strategy<Value = Inventory> {
    prop::collection::btree_map(
        any::<[u8; 32]>(),
        prop::collection::btree_set(any::<[u8; 32]>(), 1..=5),
        0..=5,
    )
    .prop_map(Inventory::from_object_versions)
}

proptest! {
    /// B03: All-zero event_id is always rejected as MalformedEnvelope without
    /// advancing highest_now or mutating the ledger.
    #[test]
    fn prop_b03_null_event_id_is_malformed_and_stateless(
        payload_digest in any::<[u8; 32]>(),
        issued_at in any::<u64>(),
        now in any::<u64>(),
        max_age in 0u64..10_000,
        max_future_skew in 0u64..10_000,
        cap in 0usize..16,
    ) {
        let mut guard = ReplayGuard::new(FreshnessWindow { max_age, max_future_skew }, cap);
        let null_ev = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest,
            issued_at,
        };
        prop_assert_eq!(
            guard.admit(null_ev, now),
            Err(ReplayError::MalformedEnvelope { event_id: [0u8; 32] })
        );
        prop_assert_eq!(guard.ledger_len(), 0);

        // Even if `now` was u64::MAX on the malformed call, a subsequent valid
        // call at t=0 does not fail with ClockRegressed because highest_now was untouched.
        if cap > 0 {
            let good_ev = PresentedEvent {
                event_id: [1u8; 32],
                payload_digest,
                issued_at: 0,
            };
            prop_assert!(guard.admit(good_ev, 0).is_ok());
        }
    }

    /// B03: At-most-once admission, Replay vs BindingConflict distinction,
    /// same-payload-different-ID independence, and clock regression fail-closed.
    #[test]
    fn prop_b03_at_most_once_binding_conflict_and_clock_regression(
        id1 in arb_nonzero_id(),
        id2 in arb_nonzero_id(),
        p1 in any::<[u8; 32]>(),
        p2 in any::<[u8; 32]>(),
        now in 1_000u64..50_000,
        max_age in 10u64..5_000,
        max_future_skew in 0u64..1_000,
        regress_by in 1u64..1_000,
    ) {
        prop_assume!(id1 != id2);
        prop_assume!(p1 != p2);

        let window = FreshnessWindow { max_age, max_future_skew };
        let mut guard = ReplayGuard::new(window, 8);
        let ev1 = PresentedEvent {
            event_id: id1,
            payload_digest: p1,
            issued_at: now,
        };

        let acc = guard.admit(ev1, now);
        prop_assert!(acc.is_ok());
        if let Ok(a) = acc {
            prop_assert_eq!(a.event_id, id1);
            prop_assert_eq!(a.payload_digest, p1);
            prop_assert_eq!(a.issued_at, now);
            prop_assert_eq!(a.fresh_until, window.fresh_until(now));
        }
        prop_assert_eq!(guard.ledger_len(), 1);

        // Exact re-presentation -> Replay
        prop_assert_eq!(
            guard.admit(ev1, now),
            Err(ReplayError::Replay {
                event_id: id1,
                first_seen_at: now,
            })
        );

        // Same event_id with changed payload_digest -> BindingConflict
        let conflicting = PresentedEvent {
            event_id: id1,
            payload_digest: p2,
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(conflicting, now),
            Err(ReplayError::BindingConflict {
                event_id: id1,
                first_seen_at: now,
            })
        );

        // Different event_id carrying identical payload_digest -> accepted as new
        let ev2 = PresentedEvent {
            event_id: id2,
            payload_digest: p1,
            issued_at: now,
        };
        prop_assert!(guard.admit(ev2, now).is_ok());
        prop_assert_eq!(guard.ledger_len(), 2);

        // Regressed clock fails closed without mutating ledger
        let earlier = now - regress_by;
        prop_assert_eq!(
            guard.admit(ev2, earlier),
            Err(ReplayError::ClockRegressed {
                highest_now: now,
                now: earlier,
            })
        );
        prop_assert_eq!(guard.ledger_len(), 2);
    }

    /// B03: Freshness boundaries (NotYetValid, Expired), fail-closed
    /// LedgerSaturated, and post-expiry pruning freeing capacity while still
    /// rejecting late re-presentation as Expired.
    #[test]
    fn prop_b03_freshness_pruning_and_saturation(
        id1 in arb_nonzero_id(),
        id2 in arb_nonzero_id(),
        p1 in any::<[u8; 32]>(),
        base_now in 1_000u64..50_000,
        max_age in 1u64..1_000,
        max_future_skew in 0u64..500,
    ) {
        prop_assume!(id1 != id2);
        let window = FreshnessWindow { max_age, max_future_skew };
        let mut guard = ReplayGuard::new(window, 1);

        // Too far in the future -> NotYetValid
        let too_future = PresentedEvent {
            event_id: id1,
            payload_digest: p1,
            issued_at: base_now + max_future_skew + 1,
        };
        prop_assert_eq!(
            guard.admit(too_future, base_now),
            Err(ReplayError::NotYetValid {
                issued_at: too_future.issued_at,
                now: base_now,
                max_future_skew,
            })
        );

        // Valid event fills capacity=1
        let ev1 = PresentedEvent {
            event_id: id1,
            payload_digest: p1,
            issued_at: base_now,
        };
        prop_assert!(guard.admit(ev1, base_now).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);

        // Second live event hits LedgerSaturated
        let ev2 = PresentedEvent {
            event_id: id2,
            payload_digest: p1,
            issued_at: base_now,
        };
        prop_assert_eq!(
            guard.admit(ev2, base_now),
            Err(ReplayError::LedgerSaturated { capacity: 1 })
        );

        // Advance past ev1's fresh_until: ev1 is pruned, late re-presentation is Expired,
        // and a fresh ev2 is now admitted into the freed slot.
        let after_expiry = window.fresh_until(base_now) + 1;
        prop_assert_eq!(
            guard.admit(ev1, after_expiry),
            Err(ReplayError::Expired {
                issued_at: base_now,
                now: after_expiry,
                max_age,
            })
        );
        prop_assert_eq!(guard.ledger_len(), 0);

        let ev2_fresh = PresentedEvent {
            event_id: id2,
            payload_digest: p1,
            issued_at: after_expiry,
        };
        prop_assert!(guard.admit(ev2_fresh, after_expiry).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);
    }

    /// B09: `object_digest` is deterministic and domain-separated across
    /// distinct object_ids; `Inventory::summary`, `diverged_objects`, and
    /// `divergence` satisfy reflexivity, anti-symmetry, strict sorting, and
    /// disjointness of `missing_local` vs `missing_remote`.
    #[test]
    fn prop_b09_inventory_digest_and_divergence_algebra(
        inv_a in arb_inventory(),
        inv_b in arb_inventory(),
        obj1 in any::<[u8; 32]>(),
        obj2 in any::<[u8; 32]>(),
        versions in prop::collection::btree_set(any::<[u8; 32]>(), 0..=4),
    ) {
        // Object digest determinism & object_id domain separation
        prop_assert_eq!(object_digest(&obj1, &versions), object_digest(&obj1, &versions));
        if obj1 != obj2 {
            prop_assert_ne!(object_digest(&obj1, &versions), object_digest(&obj2, &versions));
        }

        // Reflexivity: an inventory never diverges from itself
        prop_assert!(diverged_objects(&inv_a.summary(), &inv_a.summary()).is_empty());
        prop_assert!(divergence(&inv_a, &inv_a).is_empty());

        // Symmetry of diverged_objects and anti-symmetry of divergence
        let div_ab = divergence(&inv_a, &inv_b);
        let div_ba = divergence(&inv_b, &inv_a);
        prop_assert_eq!(div_ab.len(), div_ba.len());

        let expected_objs = diverged_objects(&inv_a.summary(), &inv_b.summary());
        let actual_objs: Vec<[u8; 32]> = div_ab.iter().map(|d| d.object_id).collect();
        prop_assert_eq!(&actual_objs, &expected_objs);

        // Strictly ascending object_ids
        for pair in actual_objs.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        for (ab, ba) in div_ab.iter().zip(div_ba.iter()) {
            prop_assert_eq!(ab.object_id, ba.object_id);
            prop_assert_eq!(&ab.missing_local, &ba.missing_remote);
            prop_assert_eq!(&ab.missing_remote, &ba.missing_local);
            // missing_local and missing_remote are strictly ascending and disjoint
            for w in ab.missing_local.windows(2) {
                prop_assert!(w[0] < w[1]);
            }
            for w in ab.missing_remote.windows(2) {
                prop_assert!(w[0] < w[1]);
            }
            let local_set: BTreeSet<[u8; 32]> = ab.missing_local.iter().copied().collect();
            let remote_set: BTreeSet<[u8; 32]> = ab.missing_remote.iter().copied().collect();
            prop_assert!(local_set.is_disjoint(&remote_set));
        }

        // Inventory::contains matches union of all object version sets
        for obj in inv_a.objects() {
            if let Some(set) = inv_a.versions(obj) {
                for ev in set {
                    prop_assert!(inv_a.contains(ev));
                }
            }
        }
    }

    /// B09: `Exchange::is_quiet()` holds if and only if both forward and
    /// backward send lists are empty.
    #[test]
    fn prop_b09_exchange_is_quiet_iff_both_send_empty(
        fwd_send in prop::collection::vec(any::<[u8; 32]>(), 0..=3),
        bwd_send in prop::collection::vec(any::<[u8; 32]>(), 0..=3),
        fwd_refused in prop::collection::vec(any::<[u8; 32]>(), 0..=3),
    ) {
        let ex = Exchange {
            divergence: Vec::<ObjectDivergence>::new(),
            forward: Transfer {
                offer: Offer {
                    send: fwd_send.clone(),
                    withheld: Vec::new(),
                    refused_by_remote: fwd_refused,
                },
                outcomes: Vec::new(),
            },
            backward: Transfer {
                offer: Offer {
                    send: bwd_send.clone(),
                    withheld: Vec::new(),
                    refused_by_remote: Vec::new(),
                },
                outcomes: Vec::new(),
            },
        };
        prop_assert_eq!(ex.is_quiet(), fwd_send.is_empty() && bwd_send.is_empty());
    }

    /// B09: An explicit empty version set in `from_object_versions` produces a
    /// summary digest that diverges from an inventory omitting that object.
    #[test]
    fn prop_b09_empty_object_entry_diverges_from_absent(obj in any::<[u8; 32]>()) {
        let mut map = BTreeMap::new();
        map.insert(obj, BTreeSet::new());
        let with_empty = Inventory::from_object_versions(map);
        let empty = Inventory::default();
        prop_assert_eq!(diverged_objects(&with_empty.summary(), &empty.summary()), vec![obj]);
        let divs = divergence(&with_empty, &empty);
        prop_assert_eq!(divs.len(), 1);
        prop_assert!(divs[0].missing_local.is_empty());
        prop_assert!(divs[0].missing_remote.is_empty());
    }
}
