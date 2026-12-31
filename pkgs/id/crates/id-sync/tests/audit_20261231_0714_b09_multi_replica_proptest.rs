//! Property-based tests for `id_sync::federation::slices::b09_anti_entropy`:
//! `object_digest`, `Inventory`, `divergence` / `diverged_objects` symmetry, and
//! 3-replica partition-heal convergence and idempotence under `reconcile`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore, RetentionPolicy, VersionHeader,
};
use id_sync::federation::slices::b08_sync_scope::SyncScopeConfig;
use id_sync::federation::slices::b09_anti_entropy::{
    Inventory, Replica, diverged_objects, divergence, object_digest, reconcile,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn object_versions_strategy() -> impl Strategy<Value = BTreeMap<[u8; 32], BTreeSet<[u8; 32]>>> {
    prop::collection::btree_map(
        any::<[u8; 32]>(),
        prop::collection::btree_set(any::<[u8; 32]>(), 1..=4),
        0..=5,
    )
}

fn make_replica(name: &str, signers: &[(&str, &SigningKey)]) -> Replica {
    let auths: Vec<SignerAuthorization> = signers
        .iter()
        .map(|(id, key)| SignerAuthorization {
            identity: (*id).to_owned(),
            verifying_key: key.verifying_key().to_bytes(),
            scopes: ["notes".to_owned()].into_iter().collect(),
        })
        .collect();
    let store = ConflictStore::new(
        auths,
        FreshnessWindow {
            max_age: 1_000_000,
            max_future_skew: 60,
        },
        RetentionPolicy { retain_for: 3_600 },
    );
    Replica::new(name, "team-a", store)
}

proptest! {
    #[test]
    fn object_digest_is_deterministic_and_sensitive_to_inputs(
        obj_a in any::<[u8; 32]>(),
        obj_b in any::<[u8; 32]>(),
        vers_a in prop::collection::btree_set(any::<[u8; 32]>(), 0..=5),
        vers_b in prop::collection::btree_set(any::<[u8; 32]>(), 0..=5),
    ) {
        prop_assert_eq!(object_digest(&obj_a, &vers_a), object_digest(&obj_a, &vers_a));
        if obj_a != obj_b || vers_a != vers_b {
            prop_assert_ne!(object_digest(&obj_a, &vers_a), object_digest(&obj_b, &vers_b));
        }
    }

    #[test]
    fn inventory_and_divergence_satisfy_antisymmetry_and_summary_agreement(
        map_a in object_versions_strategy(),
        map_b in object_versions_strategy(),
    ) {
        let inv_a = Inventory::from_object_versions(map_a.clone());
        let inv_b = Inventory::from_object_versions(map_b.clone());

        prop_assert_eq!(inv_a.object_count(), map_a.len());
        let expected_versions_a: usize = map_a.values().map(BTreeSet::len).sum();
        prop_assert_eq!(inv_a.version_count(), expected_versions_a);
        prop_assert_eq!(inv_a.is_empty(), map_a.is_empty());

        // Self-divergence is always empty.
        prop_assert!(divergence(&inv_a, &inv_a).is_empty());
        prop_assert!(diverged_objects(&inv_a.summary(), &inv_a.summary()).is_empty());

        // Forward vs backward divergence are exact mirrors.
        let ab = divergence(&inv_a, &inv_b);
        let ba = divergence(&inv_b, &inv_a);
        prop_assert_eq!(ab.len(), ba.len());
        for (fwd, rev) in ab.iter().zip(ba.iter()) {
            prop_assert_eq!(fwd.object_id, rev.object_id);
            prop_assert_eq!(&fwd.missing_local, &rev.missing_remote);
            prop_assert_eq!(&fwd.missing_remote, &rev.missing_local);
            prop_assert_eq!(fwd.missing_count(), rev.missing_count());
            prop_assert_eq!(fwd.is_symmetric(), rev.is_symmetric());
        }

        // diverged_objects agrees with divergence object_id list.
        let div_ids: Vec<[u8; 32]> = ab.iter().map(|d| d.object_id).collect();
        prop_assert_eq!(diverged_objects(&inv_a.summary(), &inv_b.summary()), div_ids);
    }

    #[test]
    fn three_replica_reconcile_converges_and_is_idempotent(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seed_c in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        ev_a in any::<[u8; 32]>(),
        ev_b in any::<[u8; 32]>(),
        ev_c in any::<[u8; 32]>(),
        body_a in prop::collection::vec(any::<u8>(), 1..=16),
        body_b in prop::collection::vec(any::<u8>(), 1..=16),
        body_c in prop::collection::vec(any::<u8>(), 1..=16),
        now in 1_000u64..100_000u64,
    ) {
        prop_assume!(ev_a != ev_b && ev_b != ev_c && ev_a != ev_c);

        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let key_c = SigningKey::from_bytes(&seed_c);
        let signers = [("alice", &key_a), ("bob", &key_b), ("carol", &key_c)];

        let mut alpha = make_replica("alpha", &signers);
        let mut beta = make_replica("beta", &signers);
        let mut gamma = make_replica("gamma", &signers);

        let hdr_a = VersionHeader {
            object_id,
            resolves: None,
            parents: Vec::new(),
            body: body_a,
        };
        let hdr_b = VersionHeader {
            object_id,
            resolves: None,
            parents: Vec::new(),
            body: body_b,
        };
        let hdr_c = VersionHeader {
            object_id,
            resolves: None,
            parents: Vec::new(),
            body: body_c,
        };

        let env_a = sign_envelope(&key_a, "alice", "notes", &hdr_a.encode(), ev_a, now);
        let env_b = sign_envelope(&key_b, "bob", "notes", &hdr_b.encode(), ev_b, now);
        let env_c = sign_envelope(&key_c, "carol", "notes", &hdr_c.encode(), ev_c, now);

        alpha.produce(&env_a, now).expect("alpha produce");
        beta.produce(&env_b, now).expect("beta produce");
        gamma.produce(&env_c, now).expect("gamma produce");

        let cfg = SyncScopeConfig {
            scope: "notes".to_owned(),
            trust_domain: "team-a".to_owned(),
            capacity: 64,
            retention: None,
        };

        // Reconcile ring: alpha <-> beta, beta <-> gamma, alpha <-> gamma.
        let _alpha_beta = reconcile(&mut alpha, &mut beta, &cfg, now + 1);
        let _beta_gamma = reconcile(&mut beta, &mut gamma, &cfg, now + 2);
        let _alpha_gamma = reconcile(&mut alpha, &mut gamma, &cfg, now + 3);

        let inv_a = alpha.inventory();
        let inv_b = beta.inventory();
        let inv_c = gamma.inventory();

        prop_assert_eq!(alpha.kept_count(), 3);
        prop_assert_eq!(beta.kept_count(), 3);
        prop_assert_eq!(gamma.kept_count(), 3);
        prop_assert_eq!(inv_a.summary(), inv_b.summary());
        prop_assert_eq!(inv_b.summary(), inv_c.summary());
        prop_assert!(divergence(&inv_a, &inv_b).is_empty());
        prop_assert!(divergence(&inv_b, &inv_c).is_empty());

        // Repeat reconciliation is an idempotent no-op.
        let repeat = reconcile(&mut alpha, &mut gamma, &cfg, now + 4);
        prop_assert!(repeat.divergence.is_empty());
        prop_assert_eq!(repeat.forward.accepted_count(), 0);
        prop_assert_eq!(repeat.backward.accepted_count(), 0);
    }
}
