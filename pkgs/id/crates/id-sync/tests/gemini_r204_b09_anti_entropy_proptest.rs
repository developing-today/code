//! Property-based tests for `id_sync::federation::slices::b09_anti_entropy`.
//!
//! Covers `object_digest` determinism and sensitivity, `Inventory` summary
//! and counting invariants, `diverged_objects` and `divergence` reflexivity,
//! anti-symmetry, ascending ordering, `ObjectDivergence` helpers, and
//! symmetric set-union convergence.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b09_anti_entropy::{
    INVENTORY_DOMAIN, Inventory, diverged_objects, divergence, object_digest,
};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = [u8; 32]> {
    (0_u8..16).prop_map(|b| [b; 32])
}

fn arb_inventory_map() -> impl Strategy<Value = BTreeMap<[u8; 32], BTreeSet<[u8; 32]>>> {
    prop::collection::btree_map(
        arb_id(),
        prop::collection::btree_set(arb_id(), 1..=6),
        0..=5,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn object_digest_is_deterministic_and_sensitive_to_object_and_versions(
        obj_a in any::<[u8; 32]>(),
        obj_b in any::<[u8; 32]>(),
        versions in prop::collection::btree_set(any::<[u8; 32]>(), 0..=6),
        extra in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(INVENTORY_DOMAIN, b"id-sync/b09-inventory/v1");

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
    fn inventory_counts_ordering_and_contains_match_underlying_map(
        map in arb_inventory_map(),
        probe in arb_id(),
    ) {
        let inv = Inventory::from_object_versions(map.clone());
        prop_assert_eq!(inv.object_count(), map.len());
        prop_assert_eq!(inv.is_empty(), map.is_empty());

        let expected_versions: usize = map.values().map(BTreeSet::len).sum();
        prop_assert_eq!(inv.version_count(), expected_versions);

        let expected_contains = map.values().any(|s| s.contains(&probe));
        prop_assert_eq!(inv.contains(&probe), expected_contains);

        let objects: Vec<[u8; 32]> = inv.objects().copied().collect();
        for pair in objects.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        let summary = inv.summary();
        prop_assert_eq!(summary.len(), map.len());
        for (obj, vers) in &map {
            prop_assert_eq!(inv.versions(obj), Some(vers));
            prop_assert_eq!(summary.get(obj), Some(&object_digest(obj, vers)));
        }
    }

    #[test]
    fn divergence_is_reflexive_antisymmetric_and_converges_on_union(
        map_a in arb_inventory_map(),
        map_b in arb_inventory_map(),
    ) {
        let inv_a = Inventory::from_object_versions(map_a.clone());
        let inv_b = Inventory::from_object_versions(map_b.clone());

        // Reflexivity: no divergence against self.
        prop_assert!(divergence(&inv_a, &inv_a).is_empty());
        prop_assert!(diverged_objects(&inv_a.summary(), &inv_a.summary()).is_empty());

        let div_ab = divergence(&inv_a, &inv_b);
        let div_ba = divergence(&inv_b, &inv_a);
        let objs_ab = diverged_objects(&inv_a.summary(), &inv_b.summary());
        let objs_ba = diverged_objects(&inv_b.summary(), &inv_a.summary());

        prop_assert_eq!(&objs_ab, &objs_ba);
        prop_assert_eq!(div_ab.len(), objs_ab.len());
        prop_assert_eq!(div_ab.len(), div_ba.len());

        // Strictly ascending object_ids and exact anti-symmetry.
        for pair in div_ab.windows(2) {
            prop_assert!(pair[0].object_id < pair[1].object_id);
        }
        for (ab, ba) in div_ab.iter().zip(div_ba.iter()) {
            prop_assert_eq!(ab.object_id, ba.object_id);
            prop_assert_eq!(&ab.missing_local, &ba.missing_remote);
            prop_assert_eq!(&ab.missing_remote, &ba.missing_local);
            prop_assert_eq!(ab.missing_count(), ab.missing_local.len() + ab.missing_remote.len());
            prop_assert_eq!(ab.is_symmetric(), ab.missing_local.len() == ab.missing_remote.len());
            prop_assert_eq!(ab.is_symmetric(), ba.is_symmetric());

            // Missing sets are strictly ascending and disjoint.
            for w in ab.missing_local.windows(2) {
                prop_assert!(w[0] < w[1]);
            }
            for w in ab.missing_remote.windows(2) {
                prop_assert!(w[0] < w[1]);
            }
            for id in &ab.missing_local {
                prop_assert!(!ab.missing_remote.contains(id));
            }
        }

        // Applying missing_local to A and missing_remote to B converges both inventories.
        let mut merged_a = map_a;
        let mut merged_b = map_b;
        for d in &div_ab {
            if !d.missing_local.is_empty() {
                merged_a
                    .entry(d.object_id)
                    .or_default()
                    .extend(d.missing_local.iter().copied());
            }
            if !d.missing_remote.is_empty() {
                merged_b
                    .entry(d.object_id)
                    .or_default()
                    .extend(d.missing_remote.iter().copied());
            }
        }
        let inv_a_after = Inventory::from_object_versions(merged_a);
        let inv_b_after = Inventory::from_object_versions(merged_b);
        prop_assert_eq!(inv_a_after.summary(), inv_b_after.summary());
        prop_assert!(divergence(&inv_a_after, &inv_b_after).is_empty());
    }
}
