#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_sync::federation::slices::b09_anti_entropy`
//! inventory digests, divergence detection, and exchange summary counters
//! (Refs #10262).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b09_anti_entropy::{
    Exchange, INVENTORY_DOMAIN, Inventory, ObjectDivergence, Offer, Transfer, diverged_objects,
    divergence, object_digest,
};

const fn id32(byte: u8) -> [u8; 32] {
    [byte; 32]
}

fn inv(entries: &[([u8; 32], &[[u8; 32]])]) -> Inventory {
    let mut map: BTreeMap<[u8; 32], BTreeSet<[u8; 32]>> = BTreeMap::new();
    for (obj, vers) in entries {
        map.insert(*obj, vers.iter().copied().collect());
    }
    Inventory::from_object_versions(map)
}

#[test]
fn object_digest_is_domain_separated_and_sensitive_to_object_and_versions() {
    assert_eq!(INVENTORY_DOMAIN, b"id-sync/b09-inventory/v1");

    let obj_a = id32(0x10);
    let obj_b = id32(0x20);
    let v1 = id32(0x01);
    let v2 = id32(0x02);

    let set_one = BTreeSet::from([v1]);
    let set_two = BTreeSet::from([v1, v2]);
    let set_two_rev = BTreeSet::from([v2, v1]);

    // Order-invariant because BTreeSet yields ascending ids.
    assert_eq!(
        object_digest(&obj_a, &set_two),
        object_digest(&obj_a, &set_two_rev)
    );
    // Distinct object ids produce distinct digests even with identical version sets.
    assert_ne!(
        object_digest(&obj_a, &set_one),
        object_digest(&obj_b, &set_one)
    );
    // Distinct version sets on the same object produce distinct digests.
    assert_ne!(
        object_digest(&obj_a, &set_one),
        object_digest(&obj_a, &set_two)
    );
}

#[test]
fn inventory_queries_and_summary_counts_reflect_held_objects() {
    let empty = Inventory::default();
    assert!(empty.is_empty());
    assert_eq!(empty.object_count(), 0);
    assert_eq!(empty.version_count(), 0);
    assert!(empty.summary().is_empty());

    let obj1 = id32(0x01);
    let obj2 = id32(0x02);
    let e1 = id32(0xA1);
    let e2 = id32(0xA2);
    let e3 = id32(0xB1);

    let inventory = inv(&[(obj2, &[e3]), (obj1, &[e2, e1])]);
    assert!(!inventory.is_empty());
    assert_eq!(inventory.object_count(), 2);
    assert_eq!(inventory.version_count(), 3);
    assert!(inventory.contains(&e1));
    assert!(inventory.contains(&e3));
    assert!(!inventory.contains(&id32(0xFF)));

    // objects() iterates ascending regardless of insertion order.
    let ordered_objects: Vec<[u8; 32]> = inventory.objects().copied().collect();
    assert_eq!(ordered_objects, vec![obj1, obj2]);
    assert_eq!(inventory.versions(&obj1), Some(&BTreeSet::from([e1, e2])));
    assert!(inventory.versions(&id32(0x99)).is_none());

    let summary = inventory.summary();
    assert_eq!(summary.len(), 2);
    assert_eq!(
        summary[&obj1],
        object_digest(&obj1, &BTreeSet::from([e1, e2]))
    );
}

#[test]
fn diverged_objects_and_divergence_report_exact_missing_sets_ascending() {
    let obj_agreed = id32(0x01);
    let obj_both_differ = id32(0x02);
    let obj_local_only = id32(0x03);
    let obj_remote_only = id32(0x04);

    let v1 = id32(0x11);
    let v2 = id32(0x12);
    let v3 = id32(0x13);
    let v4 = id32(0x14);

    let local = inv(&[
        (obj_agreed, &[v1]),
        (obj_both_differ, &[v1, v2]),
        (obj_local_only, &[v3]),
    ]);
    let remote = inv(&[
        (obj_agreed, &[v1]),
        (obj_both_differ, &[v1, v3, v4]),
        (obj_remote_only, &[v4]),
    ]);

    assert_eq!(
        diverged_objects(&local.summary(), &remote.summary()),
        vec![obj_both_differ, obj_local_only, obj_remote_only]
    );

    let diffs = divergence(&local, &remote);
    assert_eq!(
        diffs,
        vec![
            ObjectDivergence {
                object_id: obj_both_differ,
                missing_local: vec![v3, v4],
                missing_remote: vec![v2],
            },
            ObjectDivergence {
                object_id: obj_local_only,
                missing_local: Vec::new(),
                missing_remote: vec![v3],
            },
            ObjectDivergence {
                object_id: obj_remote_only,
                missing_local: vec![v4],
                missing_remote: Vec::new(),
            },
        ]
    );

    assert_eq!(diffs[0].missing_count(), 3);
    assert!(!diffs[0].is_symmetric());

    // Identical inventories have zero divergence.
    assert!(divergence(&local, &local).is_empty());

    // Symmetric divergence helper check.
    let sym = ObjectDivergence {
        object_id: obj_both_differ,
        missing_local: vec![v3],
        missing_remote: vec![v2],
    };
    assert_eq!(sym.missing_count(), 2);
    assert!(sym.is_symmetric());
}

#[test]
fn offer_transfer_and_exchange_summary_counters_match_contents() {
    let empty_offer = Offer::default();
    assert!(empty_offer.is_empty());
    assert_eq!(empty_offer.send_count(), 0);
    assert_eq!(empty_offer.withheld_count(), 0);
    assert_eq!(empty_offer.refused_count(), 0);

    let forward_offer = Offer {
        send: vec![id32(0x01), id32(0x02)],
        withheld: Vec::new(),
        refused_by_remote: vec![id32(0x09)],
    };
    assert!(!forward_offer.is_empty());
    assert_eq!(forward_offer.send_count(), 2);
    assert_eq!(forward_offer.withheld_count(), 0);
    assert_eq!(forward_offer.refused_count(), 1);

    let quiet_exchange = Exchange::default();
    assert!(quiet_exchange.is_quiet());
    assert_eq!(quiet_exchange.total_sent(), 0);
    assert_eq!(quiet_exchange.total_withheld(), 0);
    assert_eq!(quiet_exchange.diverged_object_count(), 0);

    let active_exchange = Exchange {
        divergence: vec![ObjectDivergence {
            object_id: id32(0x55),
            missing_local: vec![id32(0x03)],
            missing_remote: vec![id32(0x01), id32(0x02)],
        }],
        forward: Transfer {
            offer: forward_offer,
            outcomes: Vec::new(),
        },
        backward: Transfer {
            offer: Offer {
                send: vec![id32(0x03)],
                withheld: Vec::new(),
                refused_by_remote: Vec::new(),
            },
            outcomes: Vec::new(),
        },
    };
    assert!(!active_exchange.is_quiet());
    assert_eq!(active_exchange.total_sent(), 3);
    assert_eq!(active_exchange.total_withheld(), 0);
    assert_eq!(active_exchange.diverged_object_count(), 1);
    assert_eq!(active_exchange.forward.accepted_count(), 0);
    assert_eq!(active_exchange.forward.rejected_count(), 0);
}
