//! Property-based tests for `id_sync::federation::slices::b09_anti_entropy`
//! inventory digests, object divergence reflexivity/antisymmetry, and exact
//! set-difference invariants (Run 78 audit, seed `c05219f999046e37`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b09_anti_entropy::{
    INVENTORY_DOMAIN, Inventory, divergence, diverged_objects, object_digest,
};
use proptest::prelude::*;

fn small_id(byte: u8) -> [u8; 32] {
    [byte; 32]
}

fn arb_inventory_map() -> impl Strategy<Value = BTreeMap<[u8; 32], BTreeSet<[u8; 32]>>> {
    prop::collection::btree_map(
        (0_u8..8_u8).prop_map(small_id),
        prop::collection::btree_set((0_u8..12_u8).prop_map(small_id), 0..6),
        0..6,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_object_digest_determinism_and_sensitivity(
        obj_a in 0_u8..16_u8,
        obj_b in 0_u8..16_u8,
        versions in prop::collection::btree_set((0_u8..16_u8).prop_map(small_id), 0..6),
        extra in (16_u8..32_u8).prop_map(small_id),
    ) {
        prop_assert_eq!(INVENTORY_DOMAIN, b"id-sync/b09-inventory/v1");
        let id_a = small_id(obj_a);
        let id_b = small_id(obj_b);

        let d1 = object_digest(&id_a, &versions);
        let d2 = object_digest(&id_a, &versions);
        prop_assert_eq!(d1, d2);

        if obj_a != obj_b {
            prop_assert_ne!(d1, object_digest(&id_b, &versions));
        }

        let mut extended = versions.clone();
        extended.insert(extra);
        prop_assert_ne!(d1, object_digest(&id_a, &extended));
    }

    #[test]
    fn prop_inventory_counts_summary_and_contains(
        map in arb_inventory_map(),
        probe in (0_u8..16_u8).prop_map(small_id),
    ) {
        let inv = Inventory::from_object_versions(map.clone());
        prop_assert_eq!(inv.object_count(), map.len());
        prop_assert_eq!(inv.is_empty(), map.is_empty());
        let expected_versions: usize = map.values().map(BTreeSet::len).sum();
        prop_assert_eq!(inv.version_count(), expected_versions);
        prop_assert_eq!(inv.summary().len(), map.len());

        let expected_contains = map.values().any(|vs| vs.contains(&probe));
        prop_assert_eq!(inv.contains(&probe), expected_contains);
    }

    #[test]
    fn prop_divergence_reflexive_antisymmetric_and_exact(
        map_a in arb_inventory_map(),
        map_b in arb_inventory_map(),
    ) {
        let inv_a = Inventory::from_object_versions(map_a.clone());
        let inv_b = Inventory::from_object_versions(map_b.clone());

        // Reflexivity: no divergence with self.
        prop_assert!(divergence(&inv_a, &inv_a).is_empty());
        prop_assert!(diverged_objects(&inv_a.summary(), &inv_a.summary()).is_empty());

        let ab = divergence(&inv_a, &inv_b);
        let ba = divergence(&inv_b, &inv_a);
        prop_assert_eq!(ab.len(), ba.len());

        // Strictly ascending object IDs and exact antisymmetry.
        for pair in ab.windows(2) {
            prop_assert!(pair[0].object_id < pair[1].object_id);
        }

        let empty = BTreeSet::new();
        for (x, y) in ab.iter().zip(ba.iter()) {
            prop_assert_eq!(x.object_id, y.object_id);
            prop_assert_eq!(&x.missing_local, &y.missing_remote);
            prop_assert_eq!(&x.missing_remote, &y.missing_local);
            prop_assert_eq!(x.missing_count(), y.missing_count());
            prop_assert_eq!(x.is_symmetric(), y.is_symmetric());
            prop_assert_eq!(x.missing_count(), x.missing_local.len() + x.missing_remote.len());

            // Missing sets are strictly disjoint and match exact set difference.
            let ours = map_a.get(&x.object_id).unwrap_or(&empty);
            let theirs = map_b.get(&x.object_id).unwrap_or(&empty);
            let expected_local: Vec<[u8; 32]> = theirs.difference(ours).copied().collect();
            let expected_remote: Vec<[u8; 32]> = ours.difference(theirs).copied().collect();
            prop_assert_eq!(&x.missing_local, &expected_local);
            prop_assert_eq!(&x.missing_remote, &expected_remote);
        }
    }
}
