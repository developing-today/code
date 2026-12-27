#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b09_anti_entropy::{
    INVENTORY_DOMAIN, Inventory, ObjectDivergence, diverged_objects, divergence, object_digest,
};
use proptest::collection::{btree_map, btree_set};
use proptest::prelude::*;

fn arb_id32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_small_id32() -> impl Strategy<Value = [u8; 32]> {
    (0u8..12u8).prop_map(|b| {
        let mut arr = [0u8; 32];
        arr[0] = b;
        arr[31] = b.wrapping_mul(37).wrapping_add(1);
        arr
    })
}

fn arb_non_empty_inventory_map() -> impl Strategy<Value = BTreeMap<[u8; 32], BTreeSet<[u8; 32]>>> {
    btree_map(arb_small_id32(), btree_set(arb_small_id32(), 1..=6), 0..=8)
}

fn arb_summary_map() -> impl Strategy<Value = BTreeMap<[u8; 32], [u8; 32]>> {
    btree_map(arb_small_id32(), arb_small_id32(), 0..=10)
}

proptest! {
    #[test]
    fn object_digest_is_deterministic_and_sensitive_to_object_and_versions(
        obj1 in arb_id32(),
        obj2 in arb_id32(),
        versions in btree_set(arb_id32(), 0..=8),
        extra in arb_id32(),
    ) {
        prop_assert!(!INVENTORY_DOMAIN.is_empty());
        let d1 = object_digest(&obj1, &versions);
        let d1_repeat = object_digest(&obj1, &versions);
        prop_assert_eq!(d1, d1_repeat);

        if obj1 != obj2 {
            let d2 = object_digest(&obj2, &versions);
            prop_assert_ne!(d1, d2);
        }

        if !versions.contains(&extra) {
            let mut extended = versions.clone();
            extended.insert(extra);
            let d_ext = object_digest(&obj1, &extended);
            prop_assert_ne!(d1, d_ext);
        }
    }

    #[test]
    fn inventory_counts_summary_and_membership_match_backing_map(
        map in arb_non_empty_inventory_map(),
    ) {
        let inv = Inventory::from_object_versions(map.clone());
        prop_assert_eq!(inv.object_count(), map.len());
        prop_assert_eq!(inv.is_empty(), map.is_empty());

        let expected_versions: usize = map.values().map(BTreeSet::len).sum();
        prop_assert_eq!(inv.version_count(), expected_versions);

        let objects: Vec<[u8; 32]> = inv.objects().copied().collect();
        let expected_objects: Vec<[u8; 32]> = map.keys().copied().collect();
        prop_assert_eq!(&objects, &expected_objects);
        for pair in objects.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        let summary = inv.summary();
        prop_assert_eq!(summary.len(), map.len());
        for (obj, ids) in &map {
            prop_assert_eq!(inv.versions(obj), Some(ids));
            prop_assert_eq!(summary.get(obj), Some(&object_digest(obj, ids)));
            for ev in ids {
                prop_assert!(inv.contains(ev));
            }
        }
    }

    #[test]
    fn diverged_objects_is_irreflexive_symmetric_and_strictly_ascending(
        local in arb_summary_map(),
        remote in arb_summary_map(),
    ) {
        prop_assert!(diverged_objects(&local, &local).is_empty());

        let fwd = diverged_objects(&local, &remote);
        let rev = diverged_objects(&remote, &local);
        prop_assert_eq!(&fwd, &rev);

        for pair in fwd.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        let all_keys: BTreeSet<[u8; 32]> = local.keys().chain(remote.keys()).copied().collect();
        for key in all_keys {
            let differs = local.get(&key) != remote.get(&key);
            prop_assert_eq!(fwd.contains(&key), differs);
        }
    }

    #[test]
    fn divergence_is_irreflexive_antisymmetric_and_disjoint_per_object(
        local_map in arb_non_empty_inventory_map(),
        remote_map in arb_non_empty_inventory_map(),
    ) {
        let local = Inventory::from_object_versions(local_map);
        let remote = Inventory::from_object_versions(remote_map);

        prop_assert!(divergence(&local, &local).is_empty());

        let fwd = divergence(&local, &remote);
        let rev = divergence(&remote, &local);
        prop_assert_eq!(fwd.len(), rev.len());

        for pair in fwd.windows(2) {
            prop_assert!(pair[0].object_id < pair[1].object_id);
        }

        for (f, r) in fwd.iter().zip(rev.iter()) {
            prop_assert_eq!(f.object_id, r.object_id);
            prop_assert_eq!(&f.missing_local, &r.missing_remote);
            prop_assert_eq!(&f.missing_remote, &r.missing_local);

            prop_assert_eq!(
                f.missing_count(),
                f.missing_local.len() + f.missing_remote.len()
            );
            prop_assert_eq!(
                f.is_symmetric(),
                f.missing_local.len() == f.missing_remote.len()
            );

            for pair in f.missing_local.windows(2) {
                prop_assert!(pair[0] < pair[1]);
            }
            for pair in f.missing_remote.windows(2) {
                prop_assert!(pair[0] < pair[1]);
            }

            let local_set: BTreeSet<[u8; 32]> = f.missing_local.iter().copied().collect();
            let remote_set: BTreeSet<[u8; 32]> = f.missing_remote.iter().copied().collect();
            prop_assert!(local_set.is_disjoint(&remote_set));
        }
    }

    #[test]
    fn applying_divergence_converges_inventories_to_matching_summaries(
        mut local_map in arb_non_empty_inventory_map(),
        mut remote_map in arb_non_empty_inventory_map(),
    ) {
        let local = Inventory::from_object_versions(local_map.clone());
        let remote = Inventory::from_object_versions(remote_map.clone());

        let diffs: Vec<ObjectDivergence> = divergence(&local, &remote);
        for diff in diffs {
            if !diff.missing_local.is_empty() {
                local_map
                    .entry(diff.object_id)
                    .or_default()
                    .extend(diff.missing_local);
            }
            if !diff.missing_remote.is_empty() {
                remote_map
                    .entry(diff.object_id)
                    .or_default()
                    .extend(diff.missing_remote);
            }
        }

        let converged_local = Inventory::from_object_versions(local_map);
        let converged_remote = Inventory::from_object_versions(remote_map);
        prop_assert!(divergence(&converged_local, &converged_remote).is_empty());
        prop_assert_eq!(converged_local.summary(), converged_remote.summary());
    }

    #[test]
    fn divergence_from_empty_inventory_lists_all_remote_versions(
        remote_map in arb_non_empty_inventory_map(),
    ) {
        let empty = Inventory::default();
        let remote = Inventory::from_object_versions(remote_map.clone());

        let diffs = divergence(&empty, &remote);
        prop_assert_eq!(diffs.len(), remote_map.len());

        for diff in diffs {
            prop_assert!(diff.missing_remote.is_empty());
            let expected: Vec<[u8; 32]> = remote_map
                .get(&diff.object_id)
                .map(|s| s.iter().copied().collect())
                .unwrap_or_default();
            prop_assert_eq!(diff.missing_local, expected);
        }
    }
}
