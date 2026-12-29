//! Property-based tests for `id_sync::federation::slices::b09_anti_entropy` (Run 175 audit).
//!
//! Covers `INVENTORY_DOMAIN` and `object_digest` determinism and sensitivity,
//! `Inventory` summary and membership accounting, `diverged_objects` and
//! `divergence` antisymmetry/sorting/disjointness invariants, and
//! `Offer` / `Transfer` / `Exchange` counter invariants.
//!
//! Refs #10262, #9110, #4406.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b08_sync_scope::Exclusion;
use id_sync::federation::slices::b09_anti_entropy::{
    Exchange, INVENTORY_DOMAIN, Inventory, ObjectDivergence, Offer, Transfer, divergence,
    diverged_objects, object_digest,
};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = [u8; 32]> {
    (1_u8..=16).prop_map(|b| [b; 32])
}

fn arb_inventory() -> impl Strategy<Value = Inventory> {
    prop::collection::btree_map(
        arb_id(),
        prop::collection::btree_set(arb_id(), 1..=5),
        0..=5,
    )
    .prop_map(Inventory::from_object_versions)
}

#[test]
fn inventory_domain_and_empty_defaults() {
    assert_eq!(INVENTORY_DOMAIN, b"id-sync/b09-inventory/v1");
    let empty = Inventory::default();
    assert!(empty.is_empty());
    assert_eq!(empty.object_count(), 0);
    assert_eq!(empty.version_count(), 0);
    assert!(empty.summary().is_empty());
    assert!(divergence(&empty, &empty).is_empty());
}

proptest! {
    #[test]
    fn object_digest_is_deterministic_and_sensitive_to_object_and_versions(
        obj_a in any::<[u8; 32]>(),
        obj_b in any::<[u8; 32]>(),
        base_versions in prop::collection::btree_set(any::<[u8; 32]>(), 0..=8),
        extra in any::<[u8; 32]>(),
    ) {
        prop_assume!(obj_a != obj_b);
        prop_assume!(!base_versions.contains(&extra));

        let d1 = object_digest(&obj_a, &base_versions);
        let d2 = object_digest(&obj_a, &base_versions);
        prop_assert_eq!(d1, d2);

        let d_other_obj = object_digest(&obj_b, &base_versions);
        prop_assert_ne!(d1, d_other_obj);

        let mut extended = base_versions.clone();
        extended.insert(extra);
        let d_extended = object_digest(&obj_a, &extended);
        prop_assert_ne!(d1, d_extended);
    }

    #[test]
    fn divergence_is_antisymmetric_exact_and_sorted(
        local in arb_inventory(),
        remote in arb_inventory(),
    ) {
        prop_assert!(divergence(&local, &local).is_empty());
        prop_assert!(diverged_objects(&local.summary(), &local.summary()).is_empty());

        let fwd = divergence(&local, &remote);
        let rev = divergence(&remote, &local);
        let div_ids = diverged_objects(&local.summary(), &remote.summary());

        prop_assert_eq!(fwd.len(), div_ids.len());
        prop_assert_eq!(fwd.len(), rev.len());
        prop_assert!(div_ids.windows(2).all(|w| w[0] < w[1]));

        for ((f, r), expected_obj) in fwd.iter().zip(rev.iter()).zip(div_ids.iter()) {
            prop_assert_eq!(f.object_id, *expected_obj);
            prop_assert_eq!(r.object_id, *expected_obj);
            prop_assert_eq!(&f.missing_local, &r.missing_remote);
            prop_assert_eq!(&f.missing_remote, &r.missing_local);
            prop_assert_eq!(
                f.missing_count(),
                f.missing_local.len() + f.missing_remote.len()
            );
            prop_assert!(f.missing_count() > 0);
            prop_assert_eq!(
                f.is_symmetric(),
                f.missing_local.len() == f.missing_remote.len()
            );
            prop_assert!(f.missing_local.windows(2).all(|w| w[0] < w[1]));
            prop_assert!(f.missing_remote.windows(2).all(|w| w[0] < w[1]));

            let local_set: BTreeSet<_> = f.missing_local.iter().copied().collect();
            let remote_set: BTreeSet<_> = f.missing_remote.iter().copied().collect();
            prop_assert!(local_set.is_disjoint(&remote_set));
        }

        // Inventory counts match summary and contains().
        prop_assert_eq!(local.object_count(), local.summary().len());
        prop_assert_eq!(local.is_empty(), local.object_count() == 0);
        let mut total = 0_usize;
        for obj in local.objects() {
            let set = local.versions(obj).unwrap();
            total += set.len();
            for ev in set {
                prop_assert!(local.contains(ev));
            }
        }
        prop_assert_eq!(local.version_count(), total);
    }

    #[test]
    fn offer_transfer_and_exchange_counters_match_lengths(
        fwd_send in prop::collection::vec(any::<[u8; 32]>(), 0..=6),
        fwd_withheld in prop::collection::vec(any::<[u8; 32]>(), 0..=4),
        fwd_refused in prop::collection::vec(any::<[u8; 32]>(), 0..=4),
        bwd_send in prop::collection::vec(any::<[u8; 32]>(), 0..=6),
        bwd_withheld in prop::collection::vec(any::<[u8; 32]>(), 0..=4),
    ) {
        let forward_offer = Offer {
            send: fwd_send.clone(),
            withheld: fwd_withheld
                .iter()
                .map(|id| (*id, Exclusion::OutsideScope))
                .collect(),
            refused_by_remote: fwd_refused.clone(),
        };
        prop_assert_eq!(
            forward_offer.is_empty(),
            fwd_send.is_empty() && fwd_withheld.is_empty() && fwd_refused.is_empty()
        );
        prop_assert_eq!(forward_offer.send_count(), fwd_send.len());
        prop_assert_eq!(forward_offer.withheld_count(), fwd_withheld.len());
        prop_assert_eq!(forward_offer.refused_count(), fwd_refused.len());

        let backward_offer = Offer {
            send: bwd_send.clone(),
            withheld: bwd_withheld
                .iter()
                .map(|id| (*id, Exclusion::ExpiredRetention))
                .collect(),
            refused_by_remote: Vec::new(),
        };

        let exchange = Exchange {
            divergence: if fwd_send.is_empty() && bwd_send.is_empty() {
                Vec::new()
            } else {
                vec![ObjectDivergence {
                    object_id: [1_u8; 32],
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
        prop_assert_eq!(exchange.diverged_object_count(), exchange.divergence.len());
        prop_assert_eq!(exchange.forward.accepted_count(), 0);
        prop_assert_eq!(exchange.forward.rejected_count(), 0);

        // Verify Inventory::from_object_versions preserves an explicit single-object map.
        let mut map = BTreeMap::new();
        if let Some(&first) = fwd_send.first() {
            let mut set = BTreeSet::new();
            set.insert(first);
            map.insert([1_u8; 32], set);
        }
        let inv = Inventory::from_object_versions(map);
        prop_assert_eq!(inv.object_count(), usize::from(!fwd_send.is_empty()));
    }
}
