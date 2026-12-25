//! Property-based tests for `federation::slices::b09_anti_entropy` (#10262).
//!
//! Covers domain-separated `object_digest` determinism and sensitivity,
//! `Inventory` summary/counting invariants, `diverged_objects` and `divergence`
//! symmetry/reflexivity/ordering, and `Offer`/`Transfer`/`Exchange` counters.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::federation::slices::b08_sync_scope::Exclusion;
use id_sync::federation::slices::b09_anti_entropy::{
    Exchange, Inventory, ObjectDivergence, Offer, Transfer, divergence, diverged_objects,
    object_digest,
};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = [u8; 32]> {
    (0u8..8).prop_map(|b| [b; 32])
}

fn arb_inventory() -> impl Strategy<Value = Inventory> {
    prop::collection::btree_map(
        arb_id(),
        prop::collection::btree_set(arb_id(), 1..=5),
        0..=5,
    )
    .prop_map(Inventory::from_object_versions)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn object_digest_is_deterministic_and_sensitive_to_object_and_versions(
        obj_a in prop::array::uniform32(any::<u8>()),
        obj_b in prop::array::uniform32(any::<u8>()),
        mut versions in prop::collection::btree_set(prop::array::uniform32(any::<u8>()), 0..=6),
        extra in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assume!(obj_a != obj_b);
        let d1 = object_digest(&obj_a, &versions);
        let d2 = object_digest(&obj_a, &versions);
        prop_assert_eq!(d1, d2);
        prop_assert_ne!(d1, object_digest(&obj_b, &versions));

        if versions.insert(extra) {
            prop_assert_ne!(d1, object_digest(&obj_a, &versions));
        }
    }

    #[test]
    fn inventory_summary_counts_and_contains_are_consistent(
        inv in arb_inventory(),
        probe in arb_id(),
    ) {
        let sum = inv.summary();
        prop_assert_eq!(sum.len(), inv.object_count());
        prop_assert_eq!(inv.is_empty(), inv.object_count() == 0);

        let manual_versions: usize = inv
            .objects()
            .map(|oid| inv.versions(oid).map_or(0, BTreeSet::len))
            .sum();
        prop_assert_eq!(inv.version_count(), manual_versions);

        let manual_contains = inv
            .objects()
            .any(|oid| inv.versions(oid).is_some_and(|vs| vs.contains(&probe)));
        prop_assert_eq!(inv.contains(&probe), manual_contains);

        for (oid, digest) in &sum {
            let vs = inv.versions(oid).expect("summary key must exist in inventory");
            prop_assert_eq!(*digest, object_digest(oid, vs));
        }
    }

    #[test]
    fn divergence_is_reflexive_antisymmetric_sorted_and_matches_diverged_objects(
        local in arb_inventory(),
        remote in arb_inventory(),
    ) {
        // Reflexivity: identical inventories have zero divergence.
        prop_assert!(divergence(&local, &local).is_empty());
        prop_assert!(diverged_objects(&local.summary(), &local.summary()).is_empty());

        let div_lr = divergence(&local, &remote);
        let div_rl = divergence(&remote, &local);
        let expected_ids = diverged_objects(&local.summary(), &remote.summary());

        let lr_ids: Vec<[u8; 32]> = div_lr.iter().map(|d| d.object_id).collect();
        let rl_ids: Vec<[u8; 32]> = div_rl.iter().map(|d| d.object_id).collect();
        prop_assert_eq!(&lr_ids, &expected_ids);
        prop_assert_eq!(&rl_ids, &expected_ids);

        // Ascending order of object IDs.
        prop_assert!(lr_ids.windows(2).all(|w| w[0] < w[1]));

        // Exact antisymmetry: missing_local <-> missing_remote.
        for (lr, rl) in div_lr.iter().zip(div_rl.iter()) {
            prop_assert_eq!(lr.object_id, rl.object_id);
            prop_assert_eq!(&lr.missing_local, &rl.missing_remote);
            prop_assert_eq!(&lr.missing_remote, &rl.missing_local);
            prop_assert_eq!(
                lr.missing_count(),
                lr.missing_local.len() + lr.missing_remote.len()
            );
            prop_assert_eq!(
                lr.is_symmetric(),
                lr.missing_local.len() == lr.missing_remote.len()
            );
            prop_assert!(lr.missing_count() > 0);
            prop_assert!(lr.missing_local.windows(2).all(|w| w[0] < w[1]));
            prop_assert!(lr.missing_remote.windows(2).all(|w| w[0] < w[1]));
        }
    }

    #[test]
    fn offer_transfer_and_exchange_counters_match_contents(
        fwd_send in prop::collection::vec(arb_id(), 0..=4),
        fwd_withheld in prop::collection::vec(arb_id(), 0..=4),
        fwd_refused in prop::collection::vec(arb_id(), 0..=4),
        bwd_send in prop::collection::vec(arb_id(), 0..=4),
        bwd_withheld in prop::collection::vec(arb_id(), 0..=4),
    ) {
        let forward_offer = Offer {
            send: fwd_send.clone(),
            withheld: fwd_withheld
                .iter()
                .copied()
                .map(|id| (id, Exclusion::OutsideScope))
                .collect(),
            refused_by_remote: fwd_refused.clone(),
        };
        prop_assert_eq!(forward_offer.send_count(), fwd_send.len());
        prop_assert_eq!(forward_offer.withheld_count(), fwd_withheld.len());
        prop_assert_eq!(forward_offer.refused_count(), fwd_refused.len());
        prop_assert_eq!(
            forward_offer.is_empty(),
            fwd_send.is_empty() && fwd_withheld.is_empty() && fwd_refused.is_empty()
        );

        let backward_offer = Offer {
            send: bwd_send.clone(),
            withheld: bwd_withheld
                .iter()
                .copied()
                .map(|id| (id, Exclusion::ExpiredRetention))
                .collect(),
            refused_by_remote: Vec::new(),
        };

        let exchange = Exchange {
            divergence: if fwd_send.is_empty() && bwd_send.is_empty() {
                Vec::new()
            } else {
                vec![ObjectDivergence {
                    object_id: [1u8; 32],
                    missing_local: bwd_send.clone(),
                    missing_remote: fwd_send.clone(),
                }]
            },
            forward: Transfer {
                offer: forward_offer,
                outcomes: Vec::new(),
            },
            backward: Transfer {
                offer: backward_offer,
                outcomes: Vec::new(),
            },
        };

        prop_assert_eq!(
            exchange.is_quiet(),
            fwd_send.is_empty() && bwd_send.is_empty()
        );
        prop_assert_eq!(exchange.total_sent(), fwd_send.len() + bwd_send.len());
        prop_assert_eq!(
            exchange.total_withheld(),
            fwd_withheld.len() + bwd_withheld.len()
        );
        prop_assert_eq!(
            exchange.diverged_object_count(),
            usize::from(!(fwd_send.is_empty() && bwd_send.is_empty()))
        );
    }
}
