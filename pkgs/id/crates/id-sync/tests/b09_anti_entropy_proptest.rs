//! Property-based tests for `b09_anti_entropy` (Refs #10262, Refs #4406).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b09_anti_entropy::{
    Inventory, diverged_objects, divergence, object_digest,
};
use proptest::prelude::*;

fn id32_small() -> impl Strategy<Value = [u8; 32]> {
    (0u8..16u8).prop_map(|tag| [tag; 32])
}

fn inventory_strategy() -> impl Strategy<Value = Inventory> {
    proptest::collection::btree_map(
        id32_small(),
        proptest::collection::btree_set(id32_small(), 0..=8),
        0..=8,
    )
    .prop_map(Inventory::from_object_versions)
}

proptest! {
    #[test]
    fn object_digest_is_deterministic_and_separates_distinct_inputs(
        obj_a in id32_small(),
        obj_b in id32_small(),
        vers_a in proptest::collection::btree_set(id32_small(), 0..=8),
        vers_b in proptest::collection::btree_set(id32_small(), 0..=8),
    ) {
        let d1 = object_digest(&obj_a, &vers_a);
        let d2 = object_digest(&obj_a, &vers_a);
        prop_assert_eq!(d1, d2);

        if obj_a != obj_b || vers_a != vers_b {
            prop_assert_ne!(d1, object_digest(&obj_b, &vers_b));
        }
    }

    #[test]
    fn inventory_counts_summary_and_contains_are_consistent(inv in inventory_strategy()) {
        let summary = inv.summary();
        prop_assert_eq!(inv.object_count(), summary.len());
        prop_assert_eq!(inv.is_empty(), inv.object_count() == 0);

        let mut total_versions = 0usize;
        let obj_keys: Vec<[u8; 32]> = inv.objects().copied().collect();
        for pair in obj_keys.windows(2) {
            if let [a, b] = pair {
                prop_assert!(a < b);
            }
        }
        for obj in &obj_keys {
            if let Some(vers) = inv.versions(obj) {
                total_versions = total_versions.saturating_add(vers.len());
                prop_assert_eq!(summary.get(obj).copied(), Some(object_digest(obj, vers)));
                for ev in vers {
                    prop_assert!(inv.contains(ev));
                }
            }
        }
        prop_assert_eq!(inv.version_count(), total_versions);
    }

    #[test]
    fn diverged_objects_is_symmetric_reflexive_and_sorted(
        inv_a in inventory_strategy(),
        inv_b in inventory_strategy(),
    ) {
        let sum_a = inv_a.summary();
        let sum_b = inv_b.summary();

        prop_assert!(diverged_objects(&sum_a, &sum_a).is_empty());

        let ab = diverged_objects(&sum_a, &sum_b);
        let ba = diverged_objects(&sum_b, &sum_a);
        prop_assert_eq!(&ab, &ba);

        for pair in ab.windows(2) {
            if let [x, y] = pair {
                prop_assert!(x < y);
            }
        }
        for obj in &ab {
            prop_assert_ne!(sum_a.get(obj), sum_b.get(obj));
        }
    }

    #[test]
    fn divergence_is_antisymmetric_and_union_converges(
        inv_a in inventory_strategy(),
        inv_b in inventory_strategy(),
    ) {
        prop_assert!(divergence(&inv_a, &inv_a).is_empty());

        let div_ab = divergence(&inv_a, &inv_b);
        let div_ba = divergence(&inv_b, &inv_a);
        prop_assert_eq!(div_ab.len(), div_ba.len());

        let mut merged_a: BTreeMap<[u8; 32], BTreeSet<[u8; 32]>> = BTreeMap::new();
        for obj in inv_a.objects() {
            if let Some(vers) = inv_a.versions(obj) {
                merged_a.insert(*obj, vers.clone());
            }
        }
        let mut merged_b: BTreeMap<[u8; 32], BTreeSet<[u8; 32]>> = BTreeMap::new();
        for obj in inv_b.objects() {
            if let Some(vers) = inv_b.versions(obj) {
                merged_b.insert(*obj, vers.clone());
            }
        }

        for (ab, ba) in div_ab.iter().zip(&div_ba) {
            prop_assert_eq!(ab.object_id, ba.object_id);
            prop_assert_eq!(&ab.missing_local, &ba.missing_remote);
            prop_assert_eq!(&ab.missing_remote, &ba.missing_local);
            prop_assert_eq!(
                ab.missing_count(),
                ab.missing_local.len().saturating_add(ab.missing_remote.len())
            );
            prop_assert_eq!(
                ab.is_symmetric(),
                ab.missing_local.len() == ab.missing_remote.len()
            );

            let entry_a = merged_a.entry(ab.object_id).or_default();
            for ev in &ab.missing_local {
                entry_a.insert(*ev);
            }
            let entry_b = merged_b.entry(ab.object_id).or_default();
            for ev in &ab.missing_remote {
                entry_b.insert(*ev);
            }
        }

        let converged_a = Inventory::from_object_versions(merged_a);
        let converged_b = Inventory::from_object_versions(merged_b);
        prop_assert!(divergence(&converged_a, &converged_b).is_empty());
    }
}
