#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit suite for `id_sync::federation::slices::b09_anti_entropy` (#10262).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b09_anti_entropy::{
    Inventory, diverged_objects, divergence, object_digest,
};
use proptest::prelude::*;

fn small_id() -> impl Strategy<Value = [u8; 32]> {
    (0u8..12).prop_map(|tag| {
        let mut bytes = [0u8; 32];
        bytes[0] = tag;
        bytes[31] = tag.wrapping_mul(37);
        bytes
    })
}

fn inventory_map_strategy() -> impl Strategy<Value = BTreeMap<[u8; 32], BTreeSet<[u8; 32]>>> {
    proptest::collection::btree_map(
        small_id(),
        proptest::collection::btree_set(small_id(), 1..6),
        0..6,
    )
}

proptest! {
    #[test]
    fn object_digest_deterministic_and_sensitive_to_object_and_versions(
        obj_a in small_id(),
        obj_b in small_id(),
        versions in proptest::collection::btree_set(small_id(), 0..6),
        extra in small_id(),
    ) {
        let d1 = object_digest(&obj_a, &versions);
        let d2 = object_digest(&obj_a, &versions);
        prop_assert_eq!(d1, d2);

        if obj_a != obj_b {
            prop_assert_ne!(d1, object_digest(&obj_b, &versions));
        }

        if !versions.contains(&extra) {
            let mut extended = versions.clone();
            extended.insert(extra);
            prop_assert_ne!(d1, object_digest(&obj_a, &extended));
        }
    }

    #[test]
    fn inventory_self_divergence_empty_and_counts_consistent(
        map in inventory_map_strategy(),
    ) {
        let expected_objects = map.len();
        let expected_versions: usize = map.values().map(BTreeSet::len).sum();
        let inv = Inventory::from_object_versions(map);

        prop_assert_eq!(inv.object_count(), expected_objects);
        prop_assert_eq!(inv.version_count(), expected_versions);
        prop_assert_eq!(inv.is_empty(), expected_objects == 0);
        prop_assert!(divergence(&inv, &inv).is_empty());

        let summary = inv.summary();
        prop_assert_eq!(summary.len(), expected_objects);
        prop_assert!(diverged_objects(&summary, &summary).is_empty());
    }

    #[test]
    fn divergence_is_antisymmetric_sorted_and_disjoint(
        map_a in inventory_map_strategy(),
        map_b in inventory_map_strategy(),
    ) {
        let inv_a = Inventory::from_object_versions(map_a);
        let inv_b = Inventory::from_object_versions(map_b);

        let ab = divergence(&inv_a, &inv_b);
        let ba = divergence(&inv_b, &inv_a);

        prop_assert_eq!(ab.len(), ba.len());
        for pair in ab.windows(2) {
            prop_assert!(pair[0].object_id < pair[1].object_id);
        }

        for (lhs, rhs) in ab.iter().zip(ba.iter()) {
            prop_assert_eq!(lhs.object_id, rhs.object_id);
            prop_assert_eq!(&lhs.missing_local, &rhs.missing_remote);
            prop_assert_eq!(&lhs.missing_remote, &rhs.missing_local);
            prop_assert_eq!(lhs.missing_count(), rhs.missing_count());
            prop_assert_eq!(lhs.is_symmetric(), rhs.is_symmetric());
            prop_assert!(lhs.missing_count() > 0);

            for pair in lhs.missing_local.windows(2) {
                prop_assert!(pair[0] < pair[1]);
            }
            for pair in lhs.missing_remote.windows(2) {
                prop_assert!(pair[0] < pair[1]);
            }
            let local_set: BTreeSet<_> = lhs.missing_local.iter().copied().collect();
            for ev in &lhs.missing_remote {
                prop_assert!(!local_set.contains(ev));
            }
        }
    }

    #[test]
    fn applying_missing_versions_eliminates_all_divergence(
        mut map_a in inventory_map_strategy(),
        mut map_b in inventory_map_strategy(),
    ) {
        let inv_a = Inventory::from_object_versions(map_a.clone());
        let inv_b = Inventory::from_object_versions(map_b.clone());

        for diff in divergence(&inv_a, &inv_b) {
            map_a
                .entry(diff.object_id)
                .or_default()
                .extend(diff.missing_local);
            map_b
                .entry(diff.object_id)
                .or_default()
                .extend(diff.missing_remote);
        }

        let synced_a = Inventory::from_object_versions(map_a);
        let synced_b = Inventory::from_object_versions(map_b);
        prop_assert_eq!(synced_a.summary(), synced_b.summary());
        prop_assert!(divergence(&synced_a, &synced_b).is_empty());
    }
}
