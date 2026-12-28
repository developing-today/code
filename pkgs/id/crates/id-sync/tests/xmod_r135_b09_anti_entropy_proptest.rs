//! Property-based tests for `federation::slices::b09_anti_entropy` (B09, #10262).
//!
//! Covers inventory summary and divergence symmetry invariants, object digest
//! domain binding and sensitivity, and Offer/Exchange accounting invariants.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b08_sync_scope::Exclusion;
use id_sync::federation::slices::b09_anti_entropy::{
    Exchange, Inventory, ObjectDivergence, Offer, Transfer, divergence, diverged_objects,
    object_digest,
};
use proptest::prelude::*;

fn inventory_strategy() -> impl Strategy<Value = Inventory> {
    prop::collection::btree_map(
        (1u8..=8).prop_map(|b| [b; 32]),
        prop::collection::btree_set((1u8..=16).prop_map(|b| [b; 32]), 0..=5),
        0..=5,
    )
    .prop_map(Inventory::from_object_versions)
}

proptest! {
    #[test]
    fn inventory_summary_and_divergence_symmetry_invariants(
        inv_a in inventory_strategy(),
        inv_b in inventory_strategy(),
    ) {
        let sum_a = inv_a.summary();
        let sum_b = inv_b.summary();
        prop_assert_eq!(sum_a.len(), inv_a.object_count());
        prop_assert_eq!(sum_b.len(), inv_b.object_count());
        prop_assert_eq!(inv_a.is_empty(), inv_a.object_count() == 0);

        // Self-divergence is always empty.
        prop_assert!(diverged_objects(&sum_a, &sum_a).is_empty());
        prop_assert!(divergence(&inv_a, &inv_a).is_empty());

        let div_ab = divergence(&inv_a, &inv_b);
        let div_ba = divergence(&inv_b, &inv_a);
        prop_assert_eq!(div_ab.len(), div_ba.len());

        // Object IDs are strictly ascending and missing sets swap cleanly.
        for pair in div_ab.windows(2) {
            prop_assert!(pair[0].object_id < pair[1].object_id);
        }
        for (ab, ba) in div_ab.iter().zip(div_ba.iter()) {
            prop_assert_eq!(ab.object_id, ba.object_id);
            prop_assert_eq!(&ab.missing_local, &ba.missing_remote);
            prop_assert_eq!(&ab.missing_remote, &ba.missing_local);
            prop_assert_eq!(ab.missing_count(), ba.missing_count());
            prop_assert_eq!(ab.is_symmetric(), ab.missing_local.len() == ab.missing_remote.len());
            prop_assert_eq!(ab.is_symmetric(), ba.is_symmetric());
        }
    }

    #[test]
    fn object_digest_sensitivity_and_domain_binding(
        obj_a_byte in 1u8..=120,
        obj_b_byte in 121u8..=250,
        versions in prop::collection::btree_set(any::<[u8; 32]>(), 0..=6),
        extra in any::<[u8; 32]>(),
    ) {
        let obj_a = [obj_a_byte; 32];
        let obj_b = [obj_b_byte; 32];

        let d_a = object_digest(&obj_a, &versions);
        prop_assert_eq!(d_a, object_digest(&obj_a, &versions));
        prop_assert_ne!(d_a, object_digest(&obj_b, &versions));

        if !versions.contains(&extra) {
            let mut extended = versions;
            extended.insert(extra);
            prop_assert_ne!(d_a, object_digest(&obj_a, &extended));
        }
    }

    #[test]
    fn exchange_and_offer_accounting_invariants(
        fwd_send in prop::collection::vec(any::<[u8; 32]>(), 0..=4),
        fwd_withheld in prop::collection::vec(any::<[u8; 32]>(), 0..=4),
        fwd_refused in prop::collection::vec(any::<[u8; 32]>(), 0..=4),
        bwd_send in prop::collection::vec(any::<[u8; 32]>(), 0..=4),
        bwd_withheld in prop::collection::vec(any::<[u8; 32]>(), 0..=4),
        div_count in 0usize..=4,
    ) {
        let fwd_offer = Offer {
            send: fwd_send,
            withheld: fwd_withheld
                .into_iter()
                .map(|id| (id, Exclusion::OutsideScope))
                .collect(),
            refused_by_remote: fwd_refused,
        };
        let bwd_offer = Offer {
            send: bwd_send,
            withheld: bwd_withheld
                .into_iter()
                .map(|id| (id, Exclusion::TenantBoundary))
                .collect(),
            refused_by_remote: Vec::new(),
        };

        prop_assert_eq!(
            fwd_offer.is_empty(),
            fwd_offer.send_count() + fwd_offer.withheld_count() + fwd_offer.refused_count() == 0
        );
        prop_assert_eq!(
            bwd_offer.is_empty(),
            bwd_offer.send_count() + bwd_offer.withheld_count() + bwd_offer.refused_count() == 0
        );

        let divs: Vec<ObjectDivergence> = (0..div_count)
            .map(|i| ObjectDivergence {
                object_id: [(i as u8) + 1; 32],
                missing_local: Vec::new(),
                missing_remote: Vec::new(),
            })
            .collect();

        let expected_sent = fwd_offer.send_count() + bwd_offer.send_count();
        let expected_withheld = fwd_offer.withheld_count() + bwd_offer.withheld_count();
        let exchange = Exchange {
            divergence: divs,
            forward: Transfer {
                offer: fwd_offer,
                outcomes: Vec::new(),
            },
            backward: Transfer {
                offer: bwd_offer,
                outcomes: Vec::new(),
            },
        };

        prop_assert_eq!(exchange.total_sent(), expected_sent);
        prop_assert_eq!(exchange.total_withheld(), expected_withheld);
        prop_assert_eq!(exchange.is_quiet(), expected_sent == 0);
        prop_assert_eq!(exchange.diverged_object_count(), div_count);
    }
}
