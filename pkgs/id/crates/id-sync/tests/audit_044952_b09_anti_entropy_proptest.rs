//! Property-based tests for `federation::slices::b09_anti_entropy`.
//!
//! Run 96 (`id-sync-audit-044952-b09-anti-entropy-v1`) — strictly additive
//! invariants for `object_digest`, `Inventory`, `diverged_objects`,
//! `divergence`, `ObjectDivergence`, `Offer`, `Transfer`, and `Exchange`.
//! Refs #10262, Refs #4406, Refs #25105.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b07_conflict_report::{Digest32, ObjectId};
use id_sync::federation::slices::b09_anti_entropy::{
    Exchange, INVENTORY_DOMAIN, Inventory, ObjectDivergence, Offer, Transfer, diverged_objects,
    divergence, object_digest,
};
use id_sync::federation::slices::b32_ingest_gate::EventId;
use proptest::prelude::*;

fn id_from_u8(v: u8) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0] = v;
    out[31] = v.wrapping_mul(31).wrapping_add(7);
    out
}

fn arb_object_versions() -> impl Strategy<Value = BTreeMap<ObjectId, BTreeSet<EventId>>> {
    prop::collection::btree_map(
        (0u8..12u8).prop_map(id_from_u8),
        prop::collection::btree_set((0u8..16u8).prop_map(id_from_u8), 1..=6),
        0..=8,
    )
}

fn arb_summary() -> impl Strategy<Value = BTreeMap<ObjectId, Digest32>> {
    prop::collection::btree_map(
        (0u8..12u8).prop_map(id_from_u8),
        (0u8..32u8).prop_map(id_from_u8),
        0..=8,
    )
}

proptest! {
    #[test]
    fn object_digest_deterministic_and_object_sensitive(
        obj_a in 0u8..64u8,
        obj_b in 0u8..64u8,
        events in prop::collection::btree_set((0u8..32u8).prop_map(id_from_u8), 0..=8),
    ) {
        prop_assert_eq!(INVENTORY_DOMAIN, b"id-sync/b09-inventory/v1");
        let id_a = id_from_u8(obj_a);
        let id_b = id_from_u8(obj_b);
        let d1 = object_digest(&id_a, &events);
        let d2 = object_digest(&id_a, &events);
        prop_assert_eq!(d1, d2);
        if obj_a != obj_b {
            prop_assert_ne!(d1, object_digest(&id_b, &events));
        }
    }

    #[test]
    fn object_digest_changes_when_new_version_added(
        obj in 0u8..64u8,
        mut events in prop::collection::btree_set((0u8..32u8).prop_map(id_from_u8), 0..=8),
        extra in 32u8..64u8,
    ) {
        let obj_id = id_from_u8(obj);
        let before = object_digest(&obj_id, &events);
        let extra_id = id_from_u8(extra);
        let inserted = events.insert(extra_id);
        prop_assert!(inserted);
        let after = object_digest(&obj_id, &events);
        prop_assert_ne!(before, after);
    }

    #[test]
    fn inventory_counts_summary_and_membership(
        objects in arb_object_versions(),
        probe in (0u8..20u8).prop_map(id_from_u8),
    ) {
        let expected_objects = objects.len();
        let expected_versions: usize = objects.values().map(BTreeSet::len).sum();
        let expected_contains = objects.values().any(|set| set.contains(&probe));

        let inv = Inventory::from_object_versions(objects.clone());
        prop_assert_eq!(inv.object_count(), expected_objects);
        prop_assert_eq!(inv.version_count(), expected_versions);
        prop_assert_eq!(inv.is_empty(), expected_objects == 0);
        prop_assert_eq!(inv.contains(&probe), expected_contains);

        let keys: Vec<ObjectId> = inv.objects().copied().collect();
        let expected_keys: Vec<ObjectId> = objects.keys().copied().collect();
        prop_assert_eq!(keys, expected_keys);

        let summary = inv.summary();
        prop_assert_eq!(summary.len(), expected_objects);
        for (obj_id, set) in &objects {
            prop_assert_eq!(inv.versions(obj_id), Some(set));
            prop_assert_eq!(summary.get(obj_id).copied(), Some(object_digest(obj_id, set)));
        }
    }

    #[test]
    fn diverged_objects_reflexive_symmetric_and_sorted(
        a in arb_summary(),
        b in arb_summary(),
    ) {
        prop_assert!(diverged_objects(&a, &a).is_empty());
        let ab = diverged_objects(&a, &b);
        let ba = diverged_objects(&b, &a);
        prop_assert_eq!(&ab, &ba);
        prop_assert!(ab.windows(2).all(|w| w[0] < w[1]));

        let all_keys: BTreeSet<ObjectId> = a.keys().chain(b.keys()).copied().collect();
        for key in all_keys {
            let in_ab = ab.contains(&key);
            prop_assert_eq!(in_ab, a.get(&key) != b.get(&key));
        }
    }

    #[test]
    fn divergence_reflexive_antisymmetric_and_exact(
        map_a in arb_object_versions(),
        map_b in arb_object_versions(),
    ) {
        let inv_a = Inventory::from_object_versions(map_a.clone());
        let inv_b = Inventory::from_object_versions(map_b.clone());

        prop_assert!(divergence(&inv_a, &inv_a).is_empty());
        prop_assert!(divergence(&inv_b, &inv_b).is_empty());

        let div_ab = divergence(&inv_a, &inv_b);
        let div_ba = divergence(&inv_b, &inv_a);
        prop_assert_eq!(div_ab.len(), div_ba.len());

        let diverged_ids: Vec<ObjectId> = div_ab.iter().map(|d| d.object_id).collect();
        prop_assert_eq!(&diverged_ids, &diverged_objects(&inv_a.summary(), &inv_b.summary()));

        let empty = BTreeSet::new();
        for (ab, ba) in div_ab.iter().zip(div_ba.iter()) {
            prop_assert_eq!(ab.object_id, ba.object_id);
            prop_assert_eq!(&ab.missing_local, &ba.missing_remote);
            prop_assert_eq!(&ab.missing_remote, &ba.missing_local);
            prop_assert_eq!(ab.missing_count(), ab.missing_local.len() + ab.missing_remote.len());
            prop_assert!(ab.missing_count() > 0);
            prop_assert_eq!(ab.is_symmetric(), ab.missing_local.len() == ab.missing_remote.len());
            prop_assert!(ab.missing_local.windows(2).all(|w| w[0] < w[1]));
            prop_assert!(ab.missing_remote.windows(2).all(|w| w[0] < w[1]));

            let ours = map_a.get(&ab.object_id).unwrap_or(&empty);
            let theirs = map_b.get(&ab.object_id).unwrap_or(&empty);
            let exp_local: Vec<EventId> = theirs.difference(ours).copied().collect();
            let exp_remote: Vec<EventId> = ours.difference(theirs).copied().collect();
            prop_assert_eq!(&ab.missing_local, &exp_local);
            prop_assert_eq!(&ab.missing_remote, &exp_remote);
        }
    }

    #[test]
    fn offer_and_exchange_counts_consistent(
        send_fwd in prop::collection::vec((0u8..32u8).prop_map(id_from_u8), 0..=5),
        refused_fwd in prop::collection::vec((32u8..64u8).prop_map(id_from_u8), 0..=5),
        send_bwd in prop::collection::vec((64u8..96u8).prop_map(id_from_u8), 0..=5),
        div_count in 0usize..=4usize,
    ) {
        let offer_fwd = Offer {
            send: send_fwd.clone(),
            withheld: Vec::new(),
            refused_by_remote: refused_fwd.clone(),
        };
        prop_assert_eq!(offer_fwd.send_count(), send_fwd.len());
        prop_assert_eq!(offer_fwd.withheld_count(), 0);
        prop_assert_eq!(offer_fwd.refused_count(), refused_fwd.len());
        // Offer::is_empty requires send, withheld AND refused_by_remote
        // all empty (b09 Offer::is_empty) — an offer carrying refusals is
        // not empty even when it sends nothing (minimal failing case:
        // send_fwd = [], refused_fwd non-empty).
        prop_assert_eq!(offer_fwd.is_empty(), send_fwd.is_empty() && refused_fwd.is_empty());

        let offer_bwd = Offer {
            send: send_bwd.clone(),
            withheld: Vec::new(),
            refused_by_remote: Vec::new(),
        };

        let divs: Vec<ObjectDivergence> = (0..div_count)
            .map(|i| ObjectDivergence {
                object_id: id_from_u8(u8::try_from(i).unwrap_or(0)),
                missing_local: Vec::new(),
                missing_remote: Vec::new(),
            })
            .collect();

        let exchange = Exchange {
            divergence: divs,
            forward: Transfer {
                offer: offer_fwd,
                outcomes: Vec::new(),
            },
            backward: Transfer {
                offer: offer_bwd,
                outcomes: Vec::new(),
            },
        };
        prop_assert_eq!(exchange.diverged_object_count(), div_count);
        prop_assert_eq!(exchange.total_sent(), send_fwd.len() + send_bwd.len());
        prop_assert_eq!(exchange.total_withheld(), 0);
        prop_assert_eq!(exchange.is_quiet(), send_fwd.is_empty() && send_bwd.is_empty());
        prop_assert_eq!(exchange.forward.accepted_count(), 0);
        prop_assert_eq!(exchange.forward.rejected_count(), 0);
    }
}
