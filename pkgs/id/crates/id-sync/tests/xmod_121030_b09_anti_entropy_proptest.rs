//! Property-based tests for `id_sync::federation::slices::b09_anti_entropy`.
//!
//! Covers `object_digest` domain-separated SHA-256 framing, `Inventory` counts
//! and ordering, `diverged_objects` / `divergence` symmetry, disjointness, and
//! reconciliation closure, empty-set object boundaries, and `Offer`/`Transfer`/
//! `Exchange` counter invariants (Refs #10262, Refs #9110).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b08_sync_scope::Exclusion;
use id_sync::federation::slices::b09_anti_entropy::{
    Exchange, INVENTORY_DOMAIN, Inventory, ObjectDivergence, Offer, Transfer, diverged_objects,
    divergence, object_digest,
};
use proptest::prelude::*;
use sha2::{Digest, Sha256};

fn arb_id() -> impl Strategy<Value = [u8; 32]> {
    (0u8..12u8).prop_map(|tag| {
        let mut buf = [0u8; 32];
        buf[0] = tag;
        buf[31] = tag.wrapping_mul(17);
        buf
    })
}

fn arb_nonempty_inventory_map() -> impl Strategy<Value = BTreeMap<[u8; 32], BTreeSet<[u8; 32]>>> {
    prop::collection::btree_map(
        arb_id(),
        prop::collection::btree_set(arb_id(), 1..=6),
        0..=6,
    )
}

fn arb_exclusion() -> impl Strategy<Value = Exclusion> {
    prop::bool::ANY.prop_map(|b| {
        if b {
            Exclusion::OutsideScope
        } else {
            Exclusion::ExpiredRetention
        }
    })
}

proptest! {
    /// `object_digest` matches the documented SHA-256 wire layout
    /// (`INVENTORY_DOMAIN || object_id || count_be64 || ascending event ids`)
    /// and is sensitive to both `object_id` and `versions`.
    #[test]
    fn prop_object_digest_matches_sha256_spec_and_is_domain_separated(
        object_a in any::<[u8; 32]>(),
        object_b in any::<[u8; 32]>(),
        versions in prop::collection::btree_set(any::<[u8; 32]>(), 0..=8),
        extra_event in any::<[u8; 32]>(),
    ) {
        let digest = object_digest(&object_a, &versions);

        let mut hasher = Sha256::new();
        hasher.update(INVENTORY_DOMAIN);
        hasher.update(object_a);
        hasher.update((versions.len() as u64).to_be_bytes());
        for id in &versions {
            hasher.update(id);
        }
        let expected: [u8; 32] = hasher.finalize().into();
        prop_assert_eq!(digest, expected);

        if object_a != object_b {
            prop_assert_ne!(digest, object_digest(&object_b, &versions));
        }

        if !versions.contains(&extra_event) {
            let mut extended = versions.clone();
            extended.insert(extra_event);
            prop_assert_ne!(digest, object_digest(&object_a, &extended));
        }
    }

    /// `Inventory` accessors preserve object/version counts, strictly ascending
    /// object iteration, summary-key parity, and version membership queries.
    #[test]
    fn prop_inventory_counts_ordering_and_membership_invariants(
        map in arb_nonempty_inventory_map(),
        probe in arb_id(),
    ) {
        let inv = Inventory::from_object_versions(map.clone());
        let expected_versions: usize = map.values().map(BTreeSet::len).sum();

        prop_assert_eq!(inv.is_empty(), map.is_empty());
        prop_assert_eq!(inv.object_count(), map.len());
        prop_assert_eq!(inv.version_count(), expected_versions);

        let objs: Vec<[u8; 32]> = inv.objects().copied().collect();
        for pair in objs.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        let summary = inv.summary();
        let summary_keys: Vec<[u8; 32]> = summary.keys().copied().collect();
        prop_assert_eq!(objs, summary_keys);

        let expected_contains = map.values().any(|ids| ids.contains(&probe));
        prop_assert_eq!(inv.contains(&probe), expected_contains);

        // Self-comparison always yields empty divergence.
        prop_assert!(diverged_objects(&summary, &summary).is_empty());
        prop_assert!(divergence(&inv, &inv).is_empty());
    }

    /// `divergence` is antisymmetric in `missing_local`/`missing_remote`, yields
    /// strictly ascending disjoint missing lists per diverged object, and applying
    /// the missing versions to both sides converges to zero divergence.
    #[test]
    fn prop_divergence_antisymmetry_disjointness_and_reconciliation_closure(
        map_a in arb_nonempty_inventory_map(),
        map_b in arb_nonempty_inventory_map(),
    ) {
        let inv_a = Inventory::from_object_versions(map_a.clone());
        let inv_b = Inventory::from_object_versions(map_b.clone());

        let sum_a = inv_a.summary();
        let sum_b = inv_b.summary();
        let ids_ab = diverged_objects(&sum_a, &sum_b);
        let ids_ba = diverged_objects(&sum_b, &sum_a);
        prop_assert_eq!(&ids_ab, &ids_ba);
        for pair in ids_ab.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        let div_ab = divergence(&inv_a, &inv_b);
        let div_ba = divergence(&inv_b, &inv_a);
        prop_assert_eq!(div_ab.len(), ids_ab.len());
        prop_assert_eq!(div_ab.len(), div_ba.len());

        let mut merged_a = map_a;
        let mut merged_b = map_b;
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

            for pair in ab.missing_local.windows(2) {
                prop_assert!(pair[0] < pair[1]);
            }
            for pair in ab.missing_remote.windows(2) {
                prop_assert!(pair[0] < pair[1]);
            }
            for id in &ab.missing_local {
                prop_assert!(!ab.missing_remote.contains(id));
            }

            let entry_a = merged_a.entry(ab.object_id).or_default();
            for id in &ab.missing_local {
                entry_a.insert(*id);
            }
            let entry_b = merged_b.entry(ab.object_id).or_default();
            for id in &ab.missing_remote {
                entry_b.insert(*id);
            }
        }

        let converged_a = Inventory::from_object_versions(merged_a);
        let converged_b = Inventory::from_object_versions(merged_b);
        prop_assert_eq!(converged_a.summary(), converged_b.summary());
        prop_assert!(divergence(&converged_a, &converged_b).is_empty());
    }

    /// Boundary behavior: an `Inventory` entry with an empty version set produces
    /// a summary digest entry, so comparing against an empty `Inventory` reports
    /// that object as diverged with zero missing ids on either side.
    #[test]
    fn prop_empty_version_set_object_divergence_boundary(object_id in any::<[u8; 32]>()) {
        let mut map = BTreeMap::new();
        map.insert(object_id, BTreeSet::new());
        let with_empty_set = Inventory::from_object_versions(map);
        let completely_empty = Inventory::default();

        prop_assert!(!with_empty_set.is_empty());
        prop_assert_eq!(with_empty_set.object_count(), 1);
        prop_assert_eq!(with_empty_set.version_count(), 0);

        let divs = divergence(&with_empty_set, &completely_empty);
        prop_assert_eq!(divs.len(), 1);
        prop_assert_eq!(divs[0].object_id, object_id);
        prop_assert_eq!(divs[0].missing_count(), 0);
        prop_assert!(divs[0].is_symmetric());
    }

    /// `Offer`, `Transfer`, and `Exchange` counters accurately track send,
    /// withheld, refused, quietness, and diverged-object totals.
    #[test]
    fn prop_offer_transfer_and_exchange_counter_invariants(
        fwd_send in prop::collection::vec(arb_id(), 0..=8),
        fwd_withheld in prop::collection::vec((arb_id(), arb_exclusion()), 0..=8),
        fwd_refused in prop::collection::vec(arb_id(), 0..=8),
        bwd_send in prop::collection::vec(arb_id(), 0..=8),
        bwd_withheld in prop::collection::vec((arb_id(), arb_exclusion()), 0..=8),
        bwd_refused in prop::collection::vec(arb_id(), 0..=8),
        div_objs in prop::collection::vec(arb_id(), 0..=6),
    ) {
        let fwd_offer = Offer {
            send: fwd_send.clone(),
            withheld: fwd_withheld.clone(),
            refused_by_remote: fwd_refused.clone(),
        };
        prop_assert_eq!(fwd_offer.send_count(), fwd_send.len());
        prop_assert_eq!(fwd_offer.withheld_count(), fwd_withheld.len());
        prop_assert_eq!(fwd_offer.refused_count(), fwd_refused.len());
        prop_assert_eq!(
            fwd_offer.is_empty(),
            fwd_send.is_empty() && fwd_withheld.is_empty() && fwd_refused.is_empty()
        );

        let bwd_offer = Offer {
            send: bwd_send.clone(),
            withheld: bwd_withheld.clone(),
            refused_by_remote: bwd_refused.clone(),
        };
        prop_assert_eq!(bwd_offer.send_count(), bwd_send.len());
        prop_assert_eq!(bwd_offer.withheld_count(), bwd_withheld.len());
        prop_assert_eq!(bwd_offer.refused_count(), bwd_refused.len());

        let fwd_transfer = Transfer {
            offer: fwd_offer,
            outcomes: Vec::new(),
        };
        let bwd_transfer = Transfer {
            offer: bwd_offer,
            outcomes: Vec::new(),
        };
        prop_assert_eq!(fwd_transfer.accepted_count(), 0);
        prop_assert_eq!(fwd_transfer.rejected_count(), 0);

        let divs: Vec<ObjectDivergence> = div_objs
            .iter()
            .copied()
            .map(|object_id| ObjectDivergence {
                object_id,
                missing_local: Vec::new(),
                missing_remote: Vec::new(),
            })
            .collect();

        let exchange = Exchange {
            divergence: divs,
            forward: fwd_transfer,
            backward: bwd_transfer,
        };
        prop_assert_eq!(exchange.is_quiet(), fwd_send.is_empty() && bwd_send.is_empty());
        prop_assert_eq!(exchange.total_sent(), fwd_send.len() + bwd_send.len());
        prop_assert_eq!(
            exchange.total_withheld(),
            fwd_withheld.len() + bwd_withheld.len()
        );
        prop_assert_eq!(exchange.diverged_object_count(), div_objs.len());
    }
}
