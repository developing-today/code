//! Complementary property-based tests for `id_sync::federation::slices::b09_anti_entropy` (#10262).
//!
//! Covers SHA-256 inventory digest framing and domain separation, `Inventory`
//! count/lookup/ordering invariants, `diverged_objects` reflexivity and symmetry,
//! `divergence` antisymmetry/disjointness/reconciliation closure, empty-set
//! object boundary semantics, and `Offer`/`Transfer`/`Exchange` counter invariants.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b08_sync_scope::Exclusion;
use id_sync::federation::slices::b09_anti_entropy::{
    Exchange, INVENTORY_DOMAIN, Inventory, ObjectDivergence, Offer, Transfer, diverged_objects,
    divergence, object_digest,
};
use proptest::prelude::*;
use sha2::{Digest as _, Sha256};

fn id32(seed: u8) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0] = seed;
    out[31] = seed.wrapping_mul(31).wrapping_add(7);
    out
}

fn arb_id32_small() -> impl Strategy<Value = [u8; 32]> {
    (0u8..16).prop_map(id32)
}

fn arb_nonempty_inventory_map() -> impl Strategy<Value = BTreeMap<[u8; 32], BTreeSet<[u8; 32]>>> {
    prop::collection::btree_map(
        arb_id32_small(),
        prop::collection::btree_set(arb_id32_small(), 1..=6),
        0..=8,
    )
}

fn arb_exclusion() -> impl Strategy<Value = Exclusion> {
    prop_oneof![
        Just(Exclusion::OutsideScope),
        Just(Exclusion::ExpiredRetention),
    ]
}

proptest! {
    #[test]
    fn prop_object_digest_matches_sha256_spec_and_domain_separates(
        obj_seed in any::<u8>(),
        ev_seeds in prop::collection::btree_set(any::<u8>(), 0..=12),
        extra_seed in any::<u8>(),
    ) {
        let object_id = id32(obj_seed);
        let versions: BTreeSet<[u8; 32]> = ev_seeds.iter().copied().map(id32).collect();

        // Reference SHA-256 computation matching the documented wire framing.
        let mut hasher = Sha256::new();
        hasher.update(INVENTORY_DOMAIN);
        hasher.update(object_id);
        let len_u64 = u64::try_from(versions.len()).unwrap_or(u64::MAX);
        hasher.update(len_u64.to_be_bytes());
        for ev in &versions {
            hasher.update(ev);
        }
        let expected: [u8; 32] = hasher.finalize().into();

        let actual = object_digest(&object_id, &versions);
        prop_assert_eq!(actual, expected);

        // Changing object_id produces a different digest.
        let other_obj = id32(obj_seed.wrapping_add(1));
        prop_assert_ne!(object_digest(&other_obj, &versions), actual);

        // Inserting a brand-new event id changes the digest.
        let candidate = id32(extra_seed);
        if !versions.contains(&candidate) {
            let mut extended = versions;
            extended.insert(candidate);
            prop_assert_ne!(object_digest(&object_id, &extended), actual);
        }
    }

    #[test]
    fn prop_inventory_counts_contains_and_sorted_objects(
        map in arb_nonempty_inventory_map(),
        probe_seed in 0u8..20,
    ) {
        let inv = Inventory::from_object_versions(map.clone());

        prop_assert_eq!(inv.object_count(), map.len());
        prop_assert_eq!(inv.is_empty(), map.is_empty());

        let expected_versions: usize = map.values().map(BTreeSet::len).sum();
        prop_assert_eq!(inv.version_count(), expected_versions);

        let keys: Vec<[u8; 32]> = inv.objects().copied().collect();
        prop_assert!(keys.windows(2).all(|w| w[0] < w[1]));

        let summary = inv.summary();
        let summary_keys: Vec<[u8; 32]> = summary.keys().copied().collect();
        prop_assert_eq!(keys, summary_keys);

        for (obj, set) in &map {
            prop_assert_eq!(inv.versions(obj), Some(set));
            prop_assert_eq!(summary.get(obj).copied(), Some(object_digest(obj, set)));
        }

        let probe = id32(probe_seed);
        let expected_contains = map.values().any(|set| set.contains(&probe));
        prop_assert_eq!(inv.contains(&probe), expected_contains);
    }

    #[test]
    fn prop_diverged_objects_reflexive_symmetric_and_sorted(
        map_a in arb_nonempty_inventory_map(),
        map_b in arb_nonempty_inventory_map(),
    ) {
        let inv_a = Inventory::from_object_versions(map_a);
        let inv_b = Inventory::from_object_versions(map_b);
        let sum_a = inv_a.summary();
        let sum_b = inv_b.summary();

        prop_assert!(diverged_objects(&sum_a, &sum_a).is_empty());

        let ab = diverged_objects(&sum_a, &sum_b);
        let ba = diverged_objects(&sum_b, &sum_a);
        prop_assert_eq!(&ab, &ba);
        prop_assert!(ab.windows(2).all(|w| w[0] < w[1]));

        let all_keys: BTreeSet<[u8; 32]> = sum_a.keys().chain(sum_b.keys()).copied().collect();
        let expected: Vec<[u8; 32]> = all_keys
            .into_iter()
            .filter(|k| sum_a.get(k) != sum_b.get(k))
            .collect();
        prop_assert_eq!(ab, expected);
    }

    #[test]
    fn prop_divergence_antisymmetry_disjointness_and_reconciliation_closure(
        mut map_a in arb_nonempty_inventory_map(),
        mut map_b in arb_nonempty_inventory_map(),
    ) {
        let inv_a = Inventory::from_object_versions(map_a.clone());
        let inv_b = Inventory::from_object_versions(map_b.clone());

        prop_assert!(divergence(&inv_a, &inv_a).is_empty());

        let div_ab = divergence(&inv_a, &inv_b);
        let div_ba = divergence(&inv_b, &inv_a);
        prop_assert_eq!(div_ab.len(), div_ba.len());

        for (ab, ba) in div_ab.iter().zip(div_ba.iter()) {
            prop_assert_eq!(ab.object_id, ba.object_id);
            prop_assert_eq!(&ab.missing_local, &ba.missing_remote);
            prop_assert_eq!(&ab.missing_remote, &ba.missing_local);

            // Ascending order and strict disjointness.
            prop_assert!(ab.missing_local.windows(2).all(|w| w[0] < w[1]));
            prop_assert!(ab.missing_remote.windows(2).all(|w| w[0] < w[1]));
            let local_set: BTreeSet<[u8; 32]> = ab.missing_local.iter().copied().collect();
            let remote_set: BTreeSet<[u8; 32]> = ab.missing_remote.iter().copied().collect();
            prop_assert!(local_set.is_disjoint(&remote_set));

            prop_assert_eq!(ab.missing_count(), ab.missing_local.len() + ab.missing_remote.len());
            prop_assert_eq!(ab.is_symmetric(), ab.missing_local.len() == ab.missing_remote.len());

            // Apply bidirectional reconciliation to both maps.
            if !ab.missing_local.is_empty() {
                let entry = map_a.entry(ab.object_id).or_default();
                for ev in &ab.missing_local {
                    entry.insert(*ev);
                }
            }
            if !ab.missing_remote.is_empty() {
                let entry = map_b.entry(ab.object_id).or_default();
                for ev in &ab.missing_remote {
                    entry.insert(*ev);
                }
            }
        }

        let merged_a = Inventory::from_object_versions(map_a);
        let merged_b = Inventory::from_object_versions(map_b);
        prop_assert!(divergence(&merged_a, &merged_b).is_empty());
    }

    #[test]
    fn prop_empty_version_set_object_boundary(
        obj_seed in any::<u8>(),
    ) {
        let obj = id32(obj_seed);
        let mut local_map = BTreeMap::new();
        local_map.insert(obj, BTreeSet::new());
        let local = Inventory::from_object_versions(local_map);
        let remote = Inventory::default();

        let divs = divergence(&local, &remote);
        prop_assert_eq!(divs.len(), 1);
        prop_assert_eq!(divs[0].object_id, obj);
        prop_assert!(divs[0].missing_local.is_empty());
        prop_assert!(divs[0].missing_remote.is_empty());
        prop_assert_eq!(divs[0].missing_count(), 0);
        prop_assert!(divs[0].is_symmetric());
    }

    #[test]
    fn prop_offer_transfer_and_exchange_counters(
        fwd_send in prop::collection::vec(arb_id32_small(), 0..=8),
        fwd_withheld in prop::collection::vec((arb_id32_small(), arb_exclusion()), 0..=6),
        fwd_refused in prop::collection::vec(arb_id32_small(), 0..=6),
        bwd_send in prop::collection::vec(arb_id32_small(), 0..=8),
        bwd_withheld in prop::collection::vec((arb_id32_small(), arb_exclusion()), 0..=6),
        bwd_refused in prop::collection::vec(arb_id32_small(), 0..=6),
        div_count in 0usize..=6,
    ) {
        let fwd_offer = Offer {
            send: fwd_send.clone(),
            withheld: fwd_withheld.clone(),
            refused_by_remote: fwd_refused.clone(),
        };
        let bwd_offer = Offer {
            send: bwd_send.clone(),
            withheld: bwd_withheld.clone(),
            refused_by_remote: bwd_refused.clone(),
        };

        prop_assert_eq!(
            fwd_offer.is_empty(),
            fwd_send.is_empty() && fwd_withheld.is_empty() && fwd_refused.is_empty()
        );
        prop_assert_eq!(fwd_offer.send_count(), fwd_send.len());
        prop_assert_eq!(fwd_offer.withheld_count(), fwd_withheld.len());
        prop_assert_eq!(fwd_offer.refused_count(), fwd_refused.len());

        let forward = Transfer {
            offer: fwd_offer,
            outcomes: Vec::new(),
        };
        let backward = Transfer {
            offer: bwd_offer,
            outcomes: Vec::new(),
        };
        prop_assert_eq!(forward.accepted_count(), 0);
        prop_assert_eq!(forward.rejected_count(), 0);

        let divergences: Vec<ObjectDivergence> = (0..div_count)
            .map(|i| ObjectDivergence {
                object_id: id32(u8::try_from(i).unwrap_or(0)),
                missing_local: Vec::new(),
                missing_remote: Vec::new(),
            })
            .collect();

        let exchange = Exchange {
            divergence: divergences,
            forward,
            backward,
        };
        prop_assert_eq!(exchange.total_sent(), fwd_send.len() + bwd_send.len());
        prop_assert_eq!(exchange.total_withheld(), fwd_withheld.len() + bwd_withheld.len());
        prop_assert_eq!(exchange.is_quiet(), exchange.total_sent() == 0);
        prop_assert_eq!(exchange.diverged_object_count(), div_count);
    }
}
