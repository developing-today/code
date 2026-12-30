//! Property-based tests for `id_sync::federation::slices::b09_anti_entropy`
//! inventory digests, summary divergence detection, antisymmetry, and set
//! difference invariants.
//!
//! Producer batch: `gemini-id-sync-audit-r185` (`Refs #10262, #9110`).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b09_anti_entropy::{
    Inventory, diverged_objects, divergence, object_digest,
};
use proptest::prelude::*;

fn arb_inventory_map() -> impl Strategy<Value = BTreeMap<[u8; 32], BTreeSet<[u8; 32]>>> {
    prop::collection::btree_map(
        any::<[u8; 32]>(),
        prop::collection::btree_set(any::<[u8; 32]>(), 0..=6),
        0..=6,
    )
}

proptest! {
    #[test]
    fn object_digest_is_deterministic_and_input_sensitive(
        obj1 in any::<[u8; 32]>(),
        obj2 in any::<[u8; 32]>(),
        versions in prop::collection::btree_set(any::<[u8; 32]>(), 0..=8),
        extra_ev in any::<[u8; 32]>(),
    ) {
        let d1 = object_digest(&obj1, &versions);
        let d2 = object_digest(&obj1, &versions);
        prop_assert_eq!(d1, d2);

        if obj1 != obj2 {
            prop_assert_ne!(object_digest(&obj2, &versions), d1);
        }

        if !versions.contains(&extra_ev) {
            let mut extended = versions;
            extended.insert(extra_ev);
            prop_assert_ne!(object_digest(&obj1, &extended), d1);
        }
    }

    #[test]
    fn inventory_counts_contains_and_summary_agree(
        map in arb_inventory_map(),
        probe_ev in any::<[u8; 32]>(),
    ) {
        let expected_objects = map.len();
        let expected_versions: usize = map.values().map(BTreeSet::len).sum();
        let expected_contains = map.values().any(|s| s.contains(&probe_ev));

        let inv = Inventory::from_object_versions(map.clone());
        prop_assert_eq!(inv.object_count(), expected_objects);
        prop_assert_eq!(inv.version_count(), expected_versions);
        prop_assert_eq!(inv.is_empty(), expected_objects == 0);
        prop_assert_eq!(inv.contains(&probe_ev), expected_contains);

        let summary = inv.summary();
        prop_assert_eq!(summary.len(), expected_objects);
        for (obj_id, vers) in &map {
            prop_assert_eq!(inv.versions(obj_id), Some(vers));
            prop_assert_eq!(summary.get(obj_id).copied(), Some(object_digest(obj_id, vers)));
        }
    }

    #[test]
    fn diverged_objects_is_reflexive_symmetric_and_ascending(
        map_a in arb_inventory_map(),
        map_b in arb_inventory_map(),
    ) {
        let inv_a = Inventory::from_object_versions(map_a);
        let inv_b = Inventory::from_object_versions(map_b);
        let sum_a = inv_a.summary();
        let sum_b = inv_b.summary();

        prop_assert!(diverged_objects(&sum_a, &sum_a).is_empty());
        let ab = diverged_objects(&sum_a, &sum_b);
        let ba = diverged_objects(&sum_b, &sum_a);
        prop_assert_eq!(&ab, &ba);

        for pair in ab.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }
    }

    #[test]
    fn divergence_is_antisymmetric_and_exact_set_difference(
        map_a in arb_inventory_map(),
        map_b in arb_inventory_map(),
    ) {
        let inv_a = Inventory::from_object_versions(map_a);
        let inv_b = Inventory::from_object_versions(map_b);

        prop_assert!(divergence(&inv_a, &inv_a).is_empty());

        let div_ab = divergence(&inv_a, &inv_b);
        let div_ba = divergence(&inv_b, &inv_a);
        prop_assert_eq!(div_ab.len(), div_ba.len());

        for (ab, ba) in div_ab.iter().zip(div_ba.iter()) {
            prop_assert_eq!(ab.object_id, ba.object_id);
            prop_assert_eq!(&ab.missing_local, &ba.missing_remote);
            prop_assert_eq!(&ab.missing_remote, &ba.missing_local);
            prop_assert_eq!(
                ab.missing_count(),
                ab.missing_local.len() + ab.missing_remote.len()
            );
            prop_assert_eq!(
                ab.is_symmetric(),
                ab.missing_local.len() == ab.missing_remote.len()
            );

            let empty = BTreeSet::new();
            let ours = inv_a.versions(&ab.object_id).unwrap_or(&empty);
            let theirs = inv_b.versions(&ab.object_id).unwrap_or(&empty);
            for ev in &ab.missing_local {
                prop_assert!(theirs.contains(ev));
                prop_assert!(!ours.contains(ev));
            }
            for ev in &ab.missing_remote {
                prop_assert!(ours.contains(ev));
                prop_assert!(!theirs.contains(ev));
            }
        }
    }
}
