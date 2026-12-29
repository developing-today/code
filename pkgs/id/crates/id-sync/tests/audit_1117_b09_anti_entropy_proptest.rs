//! Property-based audit suite for `id_sync::federation::slices::b09_anti_entropy`
//! (`Refs #4406`, `Refs #25105`).
//!
//! Covers domain-separated SHA-256 `object_digest` determinism and sensitivity,
//! `Inventory` accounting and summary equivalence, `diverged_objects` symmetry,
//! irreflexivity, and strict ordering, `divergence` antisymmetry, disjointness,
//! exact set-difference reconciliation, and default accumulator invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b09_anti_entropy::{
    Exchange, INVENTORY_DOMAIN, Inventory, Offer, Transfer, diverged_objects, divergence,
    object_digest,
};
use proptest::prelude::*;
use sha2::{Digest, Sha256};

fn arb_id() -> impl Strategy<Value = [u8; 32]> {
    prop::sample::select(vec![0u8, 1, 2, 3, 4, 5, 6, 7]).prop_map(|tag| {
        let mut out = [0u8; 32];
        out[0] = tag;
        out[31] = tag.wrapping_mul(17);
        out
    })
}

fn arb_event_id() -> impl Strategy<Value = [u8; 32]> {
    prop::sample::select((0u8..24u8).collect::<Vec<_>>()).prop_map(|tag| {
        let mut out = [0u8; 32];
        out[0] = tag;
        out[15] = tag.wrapping_mul(31);
        out[31] = tag ^ 0x5A;
        out
    })
}

fn arb_inventory_map() -> impl Strategy<Value = BTreeMap<[u8; 32], BTreeSet<[u8; 32]>>> {
    prop::collection::btree_map(
        arb_id(),
        prop::collection::btree_set(arb_event_id(), 0..=8),
        0..=6,
    )
}

fn expected_digest(object_id: &[u8; 32], versions: &BTreeSet<[u8; 32]>) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(INVENTORY_DOMAIN);
    hasher.update(object_id);
    let count = u64::try_from(versions.len()).unwrap();
    hasher.update(count.to_be_bytes());
    for id in versions {
        hasher.update(id);
    }
    hasher.finalize().into()
}

proptest! {
    #[test]
    fn object_digest_matches_domain_separated_sha256_spec(
        object_id in any::<[u8; 32]>(),
        other_byte in 1u8..=255u8,
        versions in prop::collection::btree_set(any::<[u8; 32]>(), 0..=12),
        extra_event in any::<[u8; 32]>(),
    ) {
        let digest = object_digest(&object_id, &versions);
        prop_assert_eq!(digest, expected_digest(&object_id, &versions));
        // Deterministic across repeated calls.
        prop_assert_eq!(digest, object_digest(&object_id, &versions));

        // Changing object_id changes the domain-separated digest.
        let mut mutated_obj = object_id;
        mutated_obj[0] ^= other_byte;
        prop_assert_ne!(digest, object_digest(&mutated_obj, &versions));

        // Adding a strictly new event changes the digest.
        if !versions.contains(&extra_event) {
            let mut extended = versions.clone();
            extended.insert(extra_event);
            prop_assert_ne!(digest, object_digest(&object_id, &extended));
        }
    }

    #[test]
    fn inventory_accounting_and_summary_invariants(
        map in arb_inventory_map(),
        probe_obj in arb_id(),
        probe_ev in arb_event_id(),
    ) {
        let inv = Inventory::from_object_versions(map.clone());
        prop_assert_eq!(inv.object_count(), map.len());
        prop_assert_eq!(inv.is_empty(), map.is_empty());

        let expected_versions: usize = map.values().map(BTreeSet::len).sum();
        prop_assert_eq!(inv.version_count(), expected_versions);
        prop_assert_eq!(inv.versions(&probe_obj), map.get(&probe_obj));

        let expected_contains = map.values().any(|set| set.contains(&probe_ev));
        prop_assert_eq!(inv.contains(&probe_ev), expected_contains);

        let objects: Vec<[u8; 32]> = inv.objects().copied().collect();
        let expected_objects: Vec<[u8; 32]> = map.keys().copied().collect();
        prop_assert_eq!(objects, expected_objects);

        let summary = inv.summary();
        prop_assert_eq!(summary.len(), map.len());
        for (obj, versions) in &map {
            prop_assert_eq!(summary.get(obj).copied(), Some(object_digest(obj, versions)));
        }
    }

    #[test]
    fn diverged_objects_is_symmetric_irreflexive_and_strictly_sorted(
        map_a in arb_inventory_map(),
        map_b in arb_inventory_map(),
    ) {
        let inv_a = Inventory::from_object_versions(map_a);
        let inv_b = Inventory::from_object_versions(map_b);
        let sum_a = inv_a.summary();
        let sum_b = inv_b.summary();

        prop_assert!(diverged_objects(&sum_a, &sum_a).is_empty());
        prop_assert!(diverged_objects(&sum_b, &sum_b).is_empty());

        let ab = diverged_objects(&sum_a, &sum_b);
        let ba = diverged_objects(&sum_b, &sum_a);
        prop_assert_eq!(&ab, &ba);

        for pair in ab.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        let mut all_keys = BTreeSet::new();
        all_keys.extend(sum_a.keys().copied());
        all_keys.extend(sum_b.keys().copied());
        let expected: Vec<[u8; 32]> = all_keys
            .into_iter()
            .filter(|k| sum_a.get(k) != sum_b.get(k))
            .collect();
        prop_assert_eq!(ab, expected);
    }

    #[test]
    fn divergence_antisymmetry_disjointness_and_reconciliation_closure(
        map_a in arb_inventory_map(),
        map_b in arb_inventory_map(),
    ) {
        let inv_a = Inventory::from_object_versions(map_a.clone());
        let inv_b = Inventory::from_object_versions(map_b.clone());

        prop_assert!(divergence(&inv_a, &inv_a).is_empty());

        let div_ab = divergence(&inv_a, &inv_b);
        let div_ba = divergence(&inv_b, &inv_a);
        prop_assert_eq!(div_ab.len(), div_ba.len());

        let expected_objs = diverged_objects(&inv_a.summary(), &inv_b.summary());
        let div_objs: Vec<[u8; 32]> = div_ab.iter().map(|d| d.object_id).collect();
        prop_assert_eq!(div_objs, expected_objs);

        let mut reconciled_a = map_a;
        let mut reconciled_b = map_b;

        for (d_ab, d_ba) in div_ab.iter().zip(div_ba.iter()) {
            prop_assert_eq!(d_ab.object_id, d_ba.object_id);
            prop_assert_eq!(&d_ab.missing_local, &d_ba.missing_remote);
            prop_assert_eq!(&d_ab.missing_remote, &d_ba.missing_local);
            prop_assert_eq!(
                d_ab.missing_count(),
                d_ab.missing_local.len() + d_ab.missing_remote.len()
            );
            prop_assert_eq!(
                d_ab.is_symmetric(),
                d_ab.missing_local.len() == d_ab.missing_remote.len()
            );

            for pair in d_ab.missing_local.windows(2) {
                prop_assert!(pair[0] < pair[1]);
            }
            for pair in d_ab.missing_remote.windows(2) {
                prop_assert!(pair[0] < pair[1]);
            }

            let local_set: BTreeSet<[u8; 32]> = d_ab.missing_local.iter().copied().collect();
            let remote_set: BTreeSet<[u8; 32]> = d_ab.missing_remote.iter().copied().collect();
            prop_assert!(local_set.is_disjoint(&remote_set));

            reconciled_a
                .entry(d_ab.object_id)
                .or_default()
                .extend(d_ab.missing_local.iter().copied());
            reconciled_b
                .entry(d_ab.object_id)
                .or_default()
                .extend(d_ab.missing_remote.iter().copied());
        }

        // After applying both missing sets, both replicas have identical inventories
        // and zero remaining divergence.
        let final_a = Inventory::from_object_versions(reconciled_a);
        let final_b = Inventory::from_object_versions(reconciled_b);
        prop_assert_eq!(&final_a, &final_b);
        prop_assert!(divergence(&final_a, &final_b).is_empty());
    }
}

#[test]
fn default_accumulators_start_empty_and_quiet() {
    let inv = Inventory::default();
    assert!(inv.is_empty());
    assert_eq!(inv.object_count(), 0);
    assert_eq!(inv.version_count(), 0);
    assert!(inv.summary().is_empty());

    let offer = Offer::default();
    assert!(offer.is_empty());
    assert_eq!(offer.send_count(), 0);
    assert_eq!(offer.withheld_count(), 0);
    assert_eq!(offer.refused_count(), 0);

    let transfer = Transfer::default();
    assert_eq!(transfer.accepted_count(), 0);
    assert_eq!(transfer.rejected_count(), 0);

    let exchange = Exchange::default();
    assert!(exchange.is_quiet());
    assert_eq!(exchange.total_sent(), 0);
    assert_eq!(exchange.total_withheld(), 0);
    assert_eq!(exchange.diverged_object_count(), 0);
}
