//! Property-based tests for federation slice B09 (`b09_anti_entropy`).
//!
//! Covers `Inventory` summary digests, `object_digest` determinism and
//! sensitivity, `diverged_objects` symmetry and ordering, and `divergence`
//! exact set-difference / reconciliation-closure invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b32_ingest_gate.rs"]
#[allow(dead_code)]
mod b32_ingest_gate;

#[path = "../src/federation/record_join.rs"]
#[allow(dead_code)]
mod record_join;

#[path = "../src/federation/slices/b31_peer_classes.rs"]
#[allow(dead_code)]
mod b31_peer_classes;

#[path = "../src/federation/slices/b08_sync_scope.rs"]
#[allow(dead_code)]
mod b08_sync_scope;

#[path = "../src/federation/slices/b07_conflict_report.rs"]
#[allow(dead_code)]
mod b07_conflict_report;

#[path = "../src/federation/slices/b09_anti_entropy.rs"]
mod b09_anti_entropy;

use std::collections::{BTreeMap, BTreeSet};

use b07_conflict_report::ObjectId;
use b09_anti_entropy::{Inventory, diverged_objects, divergence, object_digest};
use b32_ingest_gate::EventId;
use proptest::prelude::*;

fn arb_small_id() -> impl Strategy<Value = [u8; 32]> {
    (0u8..8u8).prop_map(|tag| [tag; 32])
}

fn arb_inventory_map() -> impl Strategy<Value = BTreeMap<ObjectId, BTreeSet<EventId>>> {
    prop::collection::btree_map(
        arb_small_id(),
        prop::collection::btree_set(arb_small_id(), 1..=5),
        0..=5,
    )
}

proptest! {
    #[test]
    fn inventory_summary_and_contains_match_object_versions(
        map in arb_inventory_map(),
        probe in arb_small_id(),
    ) {
        let inv = Inventory::from_object_versions(map.clone());
        let summary = inv.summary();
        prop_assert_eq!(summary.len(), map.len());

        let mut any_contains = false;
        for (obj, vers) in &map {
            prop_assert_eq!(inv.versions(obj), Some(vers));
            prop_assert_eq!(summary.get(obj).copied(), Some(object_digest(obj, vers)));
            if vers.contains(&probe) {
                any_contains = true;
            }
        }
        prop_assert_eq!(inv.contains(&probe), any_contains);

        // Identical inventory has zero divergence against itself.
        prop_assert!(diverged_objects(&summary, &summary).is_empty());
        prop_assert!(divergence(&inv, &inv).is_empty());
    }

    #[test]
    fn divergence_is_symmetric_ascending_and_equalizes_inventories(
        map_a in arb_inventory_map(),
        map_b in arb_inventory_map(),
    ) {
        let inv_a = Inventory::from_object_versions(map_a.clone());
        let inv_b = Inventory::from_object_versions(map_b.clone());

        let sum_a = inv_a.summary();
        let sum_b = inv_b.summary();
        let div_ids_ab = diverged_objects(&sum_a, &sum_b);
        let div_ids_ba = diverged_objects(&sum_b, &sum_a);
        prop_assert_eq!(&div_ids_ab, &div_ids_ba);
        for pair in div_ids_ab.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        let divs_ab = divergence(&inv_a, &inv_b);
        let divs_ba = divergence(&inv_b, &inv_a);
        prop_assert_eq!(divs_ab.len(), div_ids_ab.len());
        prop_assert_eq!(divs_ab.len(), divs_ba.len());

        let mut reconciled_a = map_a;
        let mut reconciled_b = map_b;
        for (ab, ba) in divs_ab.iter().zip(divs_ba.iter()) {
            prop_assert_eq!(ab.object_id, ba.object_id);
            prop_assert_eq!(&ab.missing_local, &ba.missing_remote);
            prop_assert_eq!(&ab.missing_remote, &ba.missing_local);

            // Missing sets for a diverged object are non-empty in union and disjoint.
            prop_assert!(!ab.missing_local.is_empty() || !ab.missing_remote.is_empty());
            let set_l: BTreeSet<EventId> = ab.missing_local.iter().copied().collect();
            let set_r: BTreeSet<EventId> = ab.missing_remote.iter().copied().collect();
            prop_assert!(set_l.is_disjoint(&set_r));

            for &ev in &ab.missing_local {
                reconciled_a.entry(ab.object_id).or_default().insert(ev);
            }
            for &ev in &ab.missing_remote {
                reconciled_b.entry(ab.object_id).or_default().insert(ev);
            }
        }

        let after_a = Inventory::from_object_versions(reconciled_a);
        let after_b = Inventory::from_object_versions(reconciled_b);
        prop_assert!(divergence(&after_a, &after_b).is_empty());
        prop_assert_eq!(after_a.summary(), after_b.summary());
    }

    #[test]
    fn object_digest_changes_when_object_id_or_version_changes(
        obj_a in any::<ObjectId>(),
        obj_b in any::<ObjectId>(),
        ver_a in any::<EventId>(),
        ver_b in any::<EventId>(),
    ) {
        prop_assume!(obj_a != obj_b);
        prop_assume!(ver_a != ver_b);

        let mut set_1 = BTreeSet::new();
        set_1.insert(ver_a);
        let mut set_2 = set_1.clone();
        set_2.insert(ver_b);

        prop_assert_ne!(object_digest(&obj_a, &set_1), object_digest(&obj_b, &set_1));
        prop_assert_ne!(object_digest(&obj_a, &set_1), object_digest(&obj_a, &set_2));
    }
}

// ---- Divergent union (r47): `id-sync-audit-20261223-022853-b09-anti-entropy-proptest-v1` ----
// Main's version above is retained verbatim; the patch-only tests below
// are union-merged from the Drive patch post-image (divergent-r47-under80.json
// merge-candidate). Main uses #[path] includes, patch used the public id_sync API; patch imports aliased Div*/div_* so the two type universes do not collide. Inner allow added for patch unwrap()s; `i as u8` casts replaced with try_from.

use ed25519_dalek::SigningKey as DivSigningKey;
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore as DivConflictStore, RetentionPolicy as DivRetentionPolicy,
    VersionHeader as DivVersionHeader,
};
use id_sync::federation::slices::b08_sync_scope::SyncScopeConfig as DivSyncScopeConfig;
use id_sync::federation::slices::b09_anti_entropy::{
    Inventory as DivInventory, Replica as DivReplica, divergence as div_divergence,
    diverged_objects as div_diverged_objects, object_digest as div_object_digest,
    reconcile as div_reconcile,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow as DivFreshnessWindow, SignerAuthorization as DivSignerAuthorization,
    sign_envelope as div_sign_envelope,
};

fn div_key(seed: u8) -> DivSigningKey {
    DivSigningKey::from_bytes(&[seed; 32])
}

fn div_make_replica(name: &str, trust_domain: &str) -> DivReplica {
    let signers = vec![
        DivSignerAuthorization {
            identity: "node:alice".to_owned(),
            verifying_key: div_key(11).verifying_key().to_bytes(),
            scopes: BTreeSet::from(["sync/allowed".to_owned(), "sync/private".to_owned()]),
        },
        DivSignerAuthorization {
            identity: "node:bob".to_owned(),
            verifying_key: div_key(22).verifying_key().to_bytes(),
            scopes: BTreeSet::from(["sync/allowed".to_owned(), "sync/private".to_owned()]),
        },
    ];
    let store = DivConflictStore::new(
        signers,
        DivFreshnessWindow {
            max_age: 1_000,
            max_future_skew: 1_000,
        },
        DivRetentionPolicy { retain_for: 5_000 },
    );
    DivReplica::new(name, trust_domain, store)
}

fn div_arb_inventory() -> impl Strategy<Value = DivInventory> {
    prop::collection::btree_map(
        (0u8..6u8).prop_map(|b| [b; 32]),
        prop::collection::btree_set((1u8..12u8).prop_map(|b| [b; 32]), 0..5),
        0..6,
    )
    .prop_map(DivInventory::from_object_versions)
}

proptest! {
    /// `DivInventory::summary`, `div_diverged_objects`, and `div_divergence` are symmetric and
    /// report zero div_divergence for identical inventories.
    #[test]
    fn inventory_summary_and_divergence_symmetry(
        inv_a in div_arb_inventory(),
        inv_b in div_arb_inventory(),
    ) {
        let sum_a = inv_a.summary();
        let sum_b = inv_b.summary();

        // Identical inventory has zero div_divergence.
        prop_assert!(div_diverged_objects(&sum_a, &sum_a).is_empty());
        prop_assert!(div_divergence(&inv_a, &inv_a).is_empty());

        // div_diverged_objects is symmetric.
        prop_assert_eq!(div_diverged_objects(&sum_a, &sum_b), div_diverged_objects(&sum_b, &sum_a));

        // div_divergence(a, b) mirrors div_divergence(b, a) with missing_local/missing_remote swapped.
        let ab = div_divergence(&inv_a, &inv_b);
        let ba = div_divergence(&inv_b, &inv_a);
        prop_assert_eq!(ab.len(), ba.len());
        for (d_ab, d_ba) in ab.iter().zip(ba.iter()) {
            prop_assert_eq!(d_ab.object_id, d_ba.object_id);
            prop_assert_eq!(&d_ab.missing_local, &d_ba.missing_remote);
            prop_assert_eq!(&d_ab.missing_remote, &d_ba.missing_local);
        }

        // div_object_digest matches summary entries.
        for obj in inv_a.objects() {
            let versions = inv_a.versions(obj).unwrap();
            prop_assert_eq!(sum_a.get(obj), Some(&div_object_digest(obj, versions)));
        }
    }

    /// Bidirectional `div_reconcile` converges all in-scope versions across two replicas
    /// (including concurrent conflicting branches), withholds out-of-scope versions,
    /// and is quiet on immediate re-run.
    #[test]
    fn reconcile_converges_in_scope_withholds_private_and_is_idempotent(
        obj_shared in any::<[u8; 32]>(),
        obj_private in any::<[u8; 32]>(),
        a_count in 1usize..4usize,
        b_count in 1usize..4usize,
    ) {
        prop_assume!(obj_shared != obj_private);

        let now = 1_000u64;
        let mut rep_a = div_make_replica("replica-a", "domain-1");
        let mut rep_b = div_make_replica("replica-b", "domain-1");

        // DivReplica A produces `a_count` allowed versions on obj_shared and 1 private version.
        let mut prev_a: Vec<[u8; 32]> = Vec::new();
        for i in 0..a_count {
            let mut eid = [0u8; 32];
            eid[0] = 1;
            eid[1] = u8::try_from(i).unwrap() + 1;
            let payload = DivVersionHeader {
                object_id: obj_shared,
                resolves: None,
                parents: prev_a.clone(),
                body: vec![0xA0, u8::try_from(i).unwrap()],
            }
            .encode();
            let env = div_sign_envelope(&div_key(11), "node:alice", "sync/allowed", &payload, eid, now);
            rep_a.produce(&env, now).unwrap();
            prev_a = vec![eid];
        }

        let priv_eid = [0x99; 32];
        let priv_payload = DivVersionHeader {
            object_id: obj_private,
            resolves: None,
            parents: Vec::new(),
            body: b"secret".to_vec(),
        }
        .encode();
        let priv_env = div_sign_envelope(&div_key(11), "node:alice", "sync/private", &priv_payload, priv_eid, now);
        rep_a.produce(&priv_env, now).unwrap();

        // DivReplica B produces `b_count` concurrent allowed versions on obj_shared.
        let mut prev_b: Vec<[u8; 32]> = Vec::new();
        for i in 0..b_count {
            let mut eid = [0u8; 32];
            eid[0] = 2;
            eid[1] = u8::try_from(i).unwrap() + 1;
            let payload = DivVersionHeader {
                object_id: obj_shared,
                resolves: None,
                parents: prev_b.clone(),
                body: vec![0xB0, u8::try_from(i).unwrap()],
            }
            .encode();
            let env = div_sign_envelope(&div_key(22), "node:bob", "sync/allowed", &payload, eid, now);
            rep_b.produce(&env, now).unwrap();
            prev_b = vec![eid];
        }

        let config = DivSyncScopeConfig::new("sync/allowed", "domain-1");
        let ex1 = div_reconcile(&mut rep_a, &mut rep_b, &config, now + 1);

        // Allowed versions moved both ways; private version was withheld and never sent.
        prop_assert_eq!(ex1.forward.offer.send.len(), a_count);
        prop_assert_eq!(ex1.backward.offer.send.len(), b_count);
        prop_assert_eq!(ex1.forward.offer.withheld.len(), 1);
        prop_assert_eq!(ex1.forward.offer.withheld[0].0, priv_eid);
        prop_assert!(!rep_b.inventory().contains(&priv_eid));

        // Both replicas now hold identical version sets for obj_shared.
        let inv_a = rep_a.inventory();
        let inv_b = rep_b.inventory();
        prop_assert_eq!(inv_a.versions(&obj_shared), inv_b.versions(&obj_shared));
        prop_assert_eq!(
            inv_a.versions(&obj_shared).unwrap().len(),
            a_count + b_count
        );

        // Second div_reconcile is quiet (no further allowed versions to move).
        let ex2 = div_reconcile(&mut rep_a, &mut rep_b, &config, now + 2);
        prop_assert!(ex2.is_quiet());
        prop_assert_eq!(ex2.forward.offer.withheld.len(), 1);
    }
}
