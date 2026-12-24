//! Property-based tests for federation slice B09 (`b09_anti_entropy`).
//!
//! Covers `Inventory` summary digests, `object_digest` determinism and
//! sensitivity, `diverged_objects` symmetry and ordering, and `divergence`
//! exact set-difference / reconciliation-closure invariants.

#[path = "../src/federation/slices/b32_ingest_gate.rs"]
#[allow(dead_code)]
mod b32_ingest_gate;

#[path = "../src/federation/record_join.rs"]
#[allow(dead_code)]
mod record_join;

#[path = "../src/federation/slices/b31_peer_classes.rs"]
#[allow(dead_code)]
mod b31_peer_classes;

#[path = "../src/federation/slices/b08_sync_scope.rs"]
#[allow(dead_code)]
mod b08_sync_scope;

#[path = "../src/federation/slices/b07_conflict_report.rs"]
#[allow(dead_code)]
mod b07_conflict_report;

#[path = "../src/federation/slices/b09_anti_entropy.rs"]
mod b09_anti_entropy;

use std::collections::{BTreeMap, BTreeSet};

use b07_conflict_report::ObjectId;
use b09_anti_entropy::{Inventory, diverged_objects, divergence, object_digest};
use b32_ingest_gate::EventId;
use proptest::prelude::*;

fn arb_small_id() -> impl Strategy<Value = [u8; 32]> {
    (0u8..8u8).prop_map(|tag| [tag; 32])
}

fn arb_inventory_map() -> impl Strategy<Value = BTreeMap<ObjectId, BTreeSet<EventId>>> {
    prop::collection::btree_map(
        arb_small_id(),
        prop::collection::btree_set(arb_small_id(), 1..=5),
        0..=5,
    )
}

proptest! {
    #[test]
    fn inventory_summary_and_contains_match_object_versions(
        map in arb_inventory_map(),
        probe in arb_small_id(),
    ) {
        let inv = Inventory::from_object_versions(map.clone());
        let summary = inv.summary();
        prop_assert_eq!(summary.len(), map.len());

        let mut any_contains = false;
        for (obj, vers) in &map {
            prop_assert_eq!(inv.versions(obj), Some(vers));
            prop_assert_eq!(summary.get(obj).copied(), Some(object_digest(obj, vers)));
            if vers.contains(&probe) {
                any_contains = true;
            }
        }
        prop_assert_eq!(inv.contains(&probe), any_contains);

        // Identical inventory has zero divergence against itself.
        prop_assert!(diverged_objects(&summary, &summary).is_empty());
        prop_assert!(divergence(&inv, &inv).is_empty());
    }

    #[test]
    fn divergence_is_symmetric_ascending_and_equalizes_inventories(
        map_a in arb_inventory_map(),
        map_b in arb_inventory_map(),
    ) {
        let inv_a = Inventory::from_object_versions(map_a.clone());
        let inv_b = Inventory::from_object_versions(map_b.clone());

        let sum_a = inv_a.summary();
        let sum_b = inv_b.summary();
        let div_ids_ab = diverged_objects(&sum_a, &sum_b);
        let div_ids_ba = diverged_objects(&sum_b, &sum_a);
        prop_assert_eq!(&div_ids_ab, &div_ids_ba);
        for pair in div_ids_ab.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        let divs_ab = divergence(&inv_a, &inv_b);
        let divs_ba = divergence(&inv_b, &inv_a);
        prop_assert_eq!(divs_ab.len(), div_ids_ab.len());
        prop_assert_eq!(divs_ab.len(), divs_ba.len());

        let mut reconciled_a = map_a;
        let mut reconciled_b = map_b;
        for (ab, ba) in divs_ab.iter().zip(divs_ba.iter()) {
            prop_assert_eq!(ab.object_id, ba.object_id);
            prop_assert_eq!(&ab.missing_local, &ba.missing_remote);
            prop_assert_eq!(&ab.missing_remote, &ba.missing_local);

            // Missing sets for a diverged object are non-empty in union and disjoint.
            prop_assert!(!ab.missing_local.is_empty() || !ab.missing_remote.is_empty());
            let set_l: BTreeSet<EventId> = ab.missing_local.iter().copied().collect();
            let set_r: BTreeSet<EventId> = ab.missing_remote.iter().copied().collect();
            prop_assert!(set_l.is_disjoint(&set_r));

            for &ev in &ab.missing_local {
                reconciled_a.entry(ab.object_id).or_default().insert(ev);
            }
            for &ev in &ab.missing_remote {
                reconciled_b.entry(ab.object_id).or_default().insert(ev);
            }
        }

        let after_a = Inventory::from_object_versions(reconciled_a);
        let after_b = Inventory::from_object_versions(reconciled_b);
        prop_assert!(divergence(&after_a, &after_b).is_empty());
        prop_assert_eq!(after_a.summary(), after_b.summary());
    }

    #[test]
    fn object_digest_changes_when_object_id_or_version_changes(
        obj_a in any::<ObjectId>(),
        obj_b in any::<ObjectId>(),
        ver_a in any::<EventId>(),
        ver_b in any::<EventId>(),
    ) {
        prop_assume!(obj_a != obj_b);
        prop_assume!(ver_a != ver_b);

        let mut set_1 = BTreeSet::new();
        set_1.insert(ver_a);
        let mut set_2 = set_1.clone();
        set_2.insert(ver_b);

        prop_assert_ne!(object_digest(&obj_a, &set_1), object_digest(&obj_b, &set_1));
        prop_assert_ne!(object_digest(&obj_a, &set_1), object_digest(&obj_a, &set_2));
    }
}
