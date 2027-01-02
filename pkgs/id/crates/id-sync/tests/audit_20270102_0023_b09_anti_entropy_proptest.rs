//! Property-based tests for federation slice `b09_anti_entropy`.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b09_anti_entropy::{
    INVENTORY_DOMAIN, Inventory, divergence, object_digest,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn object_digest_is_deterministic(
        object_id in any::<[u8; 32]>(),
        versions in proptest::collection::btree_set(any::<[u8; 32]>(), 0..8),
    ) {
        let d1 = object_digest(&object_id, &versions);
        let d2 = object_digest(&object_id, &versions);
        prop_assert_eq!(d1, d2);
    }

    #[test]
    fn inventory_self_divergence_is_always_empty(
        object_id in any::<[u8; 32]>(),
        versions in proptest::collection::btree_set(any::<[u8; 32]>(), 1..8),
    ) {
        let mut map = BTreeMap::new();
        let expected_count = versions.len();
        map.insert(object_id, versions);
        let inv = Inventory::from_object_versions(map);
        prop_assert_eq!(inv.object_count(), 1);
        prop_assert_eq!(inv.version_count(), expected_count);
        prop_assert!(!inv.is_empty());
        prop_assert!(divergence(&inv, &inv).is_empty());
    }

    #[test]
    fn inventory_divergence_matches_symmetric_presence(
        object_id in any::<[u8; 32]>(),
        left_versions in proptest::collection::btree_set(any::<[u8; 32]>(), 0..6),
        right_versions in proptest::collection::btree_set(any::<[u8; 32]>(), 0..6),
    ) {
        let mut lmap = BTreeMap::new();
        if !left_versions.is_empty() {
            lmap.insert(object_id, left_versions.clone());
        }
        let mut rmap = BTreeMap::new();
        if !right_versions.is_empty() {
            rmap.insert(object_id, right_versions.clone());
        }
        let left = Inventory::from_object_versions(lmap);
        let right = Inventory::from_object_versions(rmap);
        let divs_lr = divergence(&left, &right);
        let divs_rl = divergence(&right, &left);
        prop_assert_eq!(divs_lr.is_empty(), left_versions == right_versions);
        prop_assert_eq!(divs_lr.len(), divs_rl.len());
    }
}

#[test]
fn inventory_domain_matches_v1_prefix() {
    assert_eq!(INVENTORY_DOMAIN, b"id-sync/b09-inventory/v1");
    let empty = Inventory::from_object_versions(BTreeMap::<[u8; 32], BTreeSet<[u8; 32]>>::new());
    assert!(empty.is_empty());
    assert_eq!(empty.object_count(), 0);
    assert_eq!(empty.version_count(), 0);
}
