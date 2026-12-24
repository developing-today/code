//! Property-based tests for `id_sync::federation::slices::b09_anti_entropy`.
//!
//! Covers `Inventory` digest determinism, `diverged_objects` / `divergence` symmetry,
//! idempotent bidirectional `reconcile` convergence, B08 scope withholding of
//! out-of-scope versions, and cross-object isolation when one object is conflicted.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore, RetentionPolicy, VersionHeader,
};
use id_sync::federation::slices::b08_sync_scope::SyncScopeConfig;
use id_sync::federation::slices::b09_anti_entropy::{
    Inventory, Replica, divergence, diverged_objects, object_digest, reconcile,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_replica(name: &str, trust_domain: &str) -> Replica {
    let signers = vec![
        SignerAuthorization {
            identity: "node:alice".to_owned(),
            verifying_key: key(11).verifying_key().to_bytes(),
            scopes: BTreeSet::from(["sync/allowed".to_owned(), "sync/private".to_owned()]),
        },
        SignerAuthorization {
            identity: "node:bob".to_owned(),
            verifying_key: key(22).verifying_key().to_bytes(),
            scopes: BTreeSet::from(["sync/allowed".to_owned(), "sync/private".to_owned()]),
        },
    ];
    let store = ConflictStore::new(
        signers,
        FreshnessWindow {
            max_age: 1_000,
            max_future_skew: 1_000,
        },
        RetentionPolicy { retain_for: 5_000 },
    );
    Replica::new(name, trust_domain, store)
}

fn arb_inventory() -> impl Strategy<Value = Inventory> {
    prop::collection::btree_map(
        (0u8..6u8).prop_map(|b| [b; 32]),
        prop::collection::btree_set((1u8..12u8).prop_map(|b| [b; 32]), 0..5),
        0..6,
    )
    .prop_map(Inventory::from_object_versions)
}

proptest! {
    /// `Inventory::summary`, `diverged_objects`, and `divergence` are symmetric and
    /// report zero divergence for identical inventories.
    #[test]
    fn inventory_summary_and_divergence_symmetry(
        inv_a in arb_inventory(),
        inv_b in arb_inventory(),
    ) {
        let sum_a = inv_a.summary();
        let sum_b = inv_b.summary();

        // Identical inventory has zero divergence.
        prop_assert!(diverged_objects(&sum_a, &sum_a).is_empty());
        prop_assert!(divergence(&inv_a, &inv_a).is_empty());

        // diverged_objects is symmetric.
        prop_assert_eq!(diverged_objects(&sum_a, &sum_b), diverged_objects(&sum_b, &sum_a));

        // divergence(a, b) mirrors divergence(b, a) with missing_local/missing_remote swapped.
        let ab = divergence(&inv_a, &inv_b);
        let ba = divergence(&inv_b, &inv_a);
        prop_assert_eq!(ab.len(), ba.len());
        for (d_ab, d_ba) in ab.iter().zip(ba.iter()) {
            prop_assert_eq!(d_ab.object_id, d_ba.object_id);
            prop_assert_eq!(&d_ab.missing_local, &d_ba.missing_remote);
            prop_assert_eq!(&d_ab.missing_remote, &d_ba.missing_local);
        }

        // object_digest matches summary entries.
        for obj in inv_a.objects() {
            let versions = inv_a.versions(obj).unwrap();
            prop_assert_eq!(sum_a.get(obj), Some(&object_digest(obj, versions)));
        }
    }

    /// Bidirectional `reconcile` converges all in-scope versions across two replicas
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
        let mut rep_a = make_replica("replica-a", "domain-1");
        let mut rep_b = make_replica("replica-b", "domain-1");

        // Replica A produces `a_count` allowed versions on obj_shared and 1 private version.
        let mut prev_a: Vec<[u8; 32]> = Vec::new();
        for i in 0..a_count {
            let mut eid = [0u8; 32];
            eid[0] = 1;
            eid[1] = (i as u8) + 1;
            let payload = VersionHeader {
                object_id: obj_shared,
                resolves: None,
                parents: prev_a.clone(),
                body: vec![0xA0, i as u8],
            }
            .encode();
            let env = sign_envelope(&key(11), "node:alice", "sync/allowed", &payload, eid, now);
            rep_a.produce(&env, now).unwrap();
            prev_a = vec![eid];
        }

        let priv_eid = [0x99; 32];
        let priv_payload = VersionHeader {
            object_id: obj_private,
            resolves: None,
            parents: Vec::new(),
            body: b"secret".to_vec(),
        }
        .encode();
        let priv_env = sign_envelope(&key(11), "node:alice", "sync/private", &priv_payload, priv_eid, now);
        rep_a.produce(&priv_env, now).unwrap();

        // Replica B produces `b_count` concurrent allowed versions on obj_shared.
        let mut prev_b: Vec<[u8; 32]> = Vec::new();
        for i in 0..b_count {
            let mut eid = [0u8; 32];
            eid[0] = 2;
            eid[1] = (i as u8) + 1;
            let payload = VersionHeader {
                object_id: obj_shared,
                resolves: None,
                parents: prev_b.clone(),
                body: vec![0xB0, i as u8],
            }
            .encode();
            let env = sign_envelope(&key(22), "node:bob", "sync/allowed", &payload, eid, now);
            rep_b.produce(&env, now).unwrap();
            prev_b = vec![eid];
        }

        let config = SyncScopeConfig::new("sync/allowed", "domain-1");
        let ex1 = reconcile(&mut rep_a, &mut rep_b, &config, now + 1);

        // Allowed versions moved both ways; private version was withheld and never sent.
        prop_assert_eq!(ex1.forward.offer.send.len(), a_count);
        prop_assert_eq!(ex1.backward.offer.send.len(), b_count);
        prop_assert_eq!(ex1.forward.offer.withheld.len(), 1);
        prop_assert_eq!(ex1.forward.offer.withheld[0].0, priv_eid);
        prop_assert!(!rep_b.inventory().contains(&priv_eid));

        // Both replicas now hold identical version sets for obj_shared.
        let versions_a = rep_a.inventory().versions(&obj_shared);
        let versions_b = rep_b.inventory().versions(&obj_shared);
        prop_assert_eq!(versions_a, versions_b);
        prop_assert_eq!(
            rep_a.inventory().versions(&obj_shared).unwrap().len(),
            a_count + b_count
        );

        // Second reconcile is quiet (no further allowed versions to move).
        let ex2 = reconcile(&mut rep_a, &mut rep_b, &config, now + 2);
        prop_assert!(ex2.is_quiet());
        prop_assert_eq!(ex2.forward.offer.withheld.len(), 1);
    }
}
