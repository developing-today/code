//! Property-based tests for `id_sync::federation::slices::b09_anti_entropy`.
//!
//! Covers `object_digest` determinism and sensitivity, `Inventory` summary and
//! count invariants, and `diverged_objects`/`divergence` symmetry and
//! convergence under union merge.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b07_conflict_report::ObjectId;
use id_sync::federation::slices::b09_anti_entropy::{
    Inventory, diverged_objects, divergence, object_digest,
};
use id_sync::federation::slices::b32_ingest_gate::EventId;
use proptest::prelude::*;

fn obj_id(tag: u8) -> ObjectId {
    [tag; 32]
}

fn ev_id(tag: u8) -> EventId {
    [tag; 32]
}

fn arb_inventory_map() -> impl Strategy<Value = BTreeMap<ObjectId, BTreeSet<EventId>>> {
    prop::collection::btree_map(
        0u8..8u8,
        prop::collection::btree_set(0u8..16u8, 1..=6),
        0..=6,
    )
    .prop_map(|raw| {
        raw.into_iter()
            .map(|(o, evs)| (obj_id(o), evs.into_iter().map(ev_id).collect()))
            .collect()
    })
}

proptest! {
    #[test]
    fn object_digest_is_deterministic_and_sensitive(
        o1 in 0u8..128u8,
        o2_delta in 1u8..120u8,
        ev_tags in prop::collection::btree_set(0u8..200u8, 0..=8),
        extra_ev in 200u8..=255u8,
    ) {
        let object1 = obj_id(o1);
        let object2 = obj_id(o1 + o2_delta);
        let versions: BTreeSet<EventId> = ev_tags.into_iter().map(ev_id).collect();

        let d1 = object_digest(&object1, &versions);
        prop_assert_eq!(d1, object_digest(&object1, &versions));
        prop_assert_ne!(d1, object_digest(&object2, &versions));

        let mut extended = versions;
        extended.insert(ev_id(extra_ev));
        prop_assert_ne!(d1, object_digest(&object1, &extended));
    }

    #[test]
    fn inventory_summary_counts_and_contains_match_underlying_map(
        map in arb_inventory_map(),
        probe_ev in 0u8..20u8,
    ) {
        let inv = Inventory::from_object_versions(map.clone());
        prop_assert_eq!(inv.object_count(), map.len());
        prop_assert_eq!(inv.is_empty(), map.is_empty());

        let expected_versions: usize = map.values().map(BTreeSet::len).sum();
        prop_assert_eq!(inv.version_count(), expected_versions);

        let keys: Vec<ObjectId> = inv.objects().copied().collect();
        let expected_keys: Vec<ObjectId> = map.keys().copied().collect();
        prop_assert_eq!(keys, expected_keys);

        let summary = inv.summary();
        prop_assert_eq!(summary.len(), map.len());
        for (obj, evs) in &map {
            prop_assert_eq!(inv.versions(obj), Some(evs));
            prop_assert_eq!(summary.get(obj).copied(), Some(object_digest(obj, evs)));
        }

        let probe = ev_id(probe_ev);
        let expected_contains = map.values().any(|s| s.contains(&probe));
        prop_assert_eq!(inv.contains(&probe), expected_contains);
    }

    #[test]
    fn diverged_objects_and_divergence_are_symmetric_and_converge(
        map_a in arb_inventory_map(),
        map_b in arb_inventory_map(),
    ) {
        let inv_a = Inventory::from_object_versions(map_a.clone());
        let inv_b = Inventory::from_object_versions(map_b.clone());

        // Reflexivity: identical inventories have zero divergence.
        prop_assert!(diverged_objects(&inv_a.summary(), &inv_a.summary()).is_empty());
        prop_assert!(divergence(&inv_a, &inv_a).is_empty());

        // Summary divergence is symmetric and strictly ascending.
        let sum_a = inv_a.summary();
        let sum_b = inv_b.summary();
        let div_ab_objs = diverged_objects(&sum_a, &sum_b);
        let div_ba_objs = diverged_objects(&sum_b, &sum_a);
        prop_assert_eq!(&div_ab_objs, &div_ba_objs);
        prop_assert!(div_ab_objs.windows(2).all(|w| w[0] < w[1]));

        // Per-object divergence is exact and anti-symmetric in missing_local/missing_remote.
        let div_ab = divergence(&inv_a, &inv_b);
        let div_ba = divergence(&inv_b, &inv_a);
        prop_assert_eq!(div_ab.len(), div_ab_objs.len());
        prop_assert_eq!(div_ab.len(), div_ba.len());

        let mut merged_a = map_a;
        let mut merged_b = map_b;

        for (d_ab, d_ba) in div_ab.iter().zip(div_ba.iter()) {
            prop_assert_eq!(d_ab.object_id, d_ba.object_id);
            prop_assert_eq!(&d_ab.missing_local, &d_ba.missing_remote);
            prop_assert_eq!(&d_ab.missing_remote, &d_ba.missing_local);
            prop_assert!(d_ab.missing_count() > 0);
            prop_assert_eq!(
                d_ab.is_symmetric(),
                d_ab.missing_local.len() == d_ab.missing_remote.len()
            );

            let ml: BTreeSet<EventId> = d_ab.missing_local.iter().copied().collect();
            let mr: BTreeSet<EventId> = d_ab.missing_remote.iter().copied().collect();
            prop_assert!(ml.is_disjoint(&mr));

            // Apply missing versions in both directions to verify convergence.
            if !d_ab.missing_local.is_empty() {
                merged_a
                    .entry(d_ab.object_id)
                    .or_default()
                    .extend(d_ab.missing_local.iter().copied());
            }
            if !d_ab.missing_remote.is_empty() {
                merged_b
                    .entry(d_ab.object_id)
                    .or_default()
                    .extend(d_ab.missing_remote.iter().copied());
            }
        }

        let inv_merged_a = Inventory::from_object_versions(merged_a);
        let inv_merged_b = Inventory::from_object_versions(merged_b);
        prop_assert_eq!(&inv_merged_a, &inv_merged_b);
        prop_assert!(divergence(&inv_merged_a, &inv_merged_b).is_empty());
    }
}
