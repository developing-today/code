#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore, RetentionPolicy, VersionHeader,
};
use id_sync::federation::slices::b08_sync_scope::{Exclusion, SyncScopeConfig};
use id_sync::federation::slices::b09_anti_entropy::{
    INVENTORY_DOMAIN, Inventory, Replica, divergence, diverged_objects, object_digest, reconcile,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn make_replica(name: &str, trust_domain: &str, keys: &[(&str, &SigningKey, &str)]) -> Replica {
    let signers = keys
        .iter()
        .map(|(id, key, scope)| SignerAuthorization {
            identity: (*id).to_owned(),
            verifying_key: key.verifying_key().to_bytes(),
            scopes: BTreeSet::from([(*scope).to_owned()]),
        })
        .collect();
    let store = ConflictStore::new(
        signers,
        FreshnessWindow {
            max_age: 600,
            max_future_skew: 60,
        },
        RetentionPolicy { retain_for: 300 },
    );
    Replica::new(name, trust_domain, store)
}

fn arb_inventory() -> impl Strategy<Value = Inventory> {
    prop::collection::btree_map(
        any::<[u8; 32]>(),
        prop::collection::btree_set(any::<[u8; 32]>(), 1..=4),
        0..=4,
    )
    .prop_map(Inventory::from_object_versions)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn object_digest_and_inventory_counts_invariants(
        obj_a in any::<[u8; 32]>(),
        obj_b in any::<[u8; 32]>(),
        versions in prop::collection::btree_set(any::<[u8; 32]>(), 1..=6),
    ) {
        prop_assert!(!INVENTORY_DOMAIN.is_empty());
        let d1 = object_digest(&obj_a, &versions);
        let d2 = object_digest(&obj_a, &versions);
        prop_assert_eq!(d1, d2);
        if obj_a != obj_b {
            prop_assert_ne!(d1, object_digest(&obj_b, &versions));
        }

        let mut map = BTreeMap::new();
        map.insert(obj_a, versions.clone());
        let inv = Inventory::from_object_versions(map);
        prop_assert!(!inv.is_empty());
        prop_assert_eq!(inv.object_count(), 1);
        prop_assert_eq!(inv.version_count(), versions.len());
        for v in &versions {
            prop_assert!(inv.contains(v));
        }
    }

    #[test]
    fn divergence_is_antisymmetric_and_empty_for_identical_inventories(
        a in arb_inventory(),
        b in arb_inventory(),
    ) {
        prop_assert!(divergence(&a, &a).is_empty());
        prop_assert!(diverged_objects(&a.summary(), &a.summary()).is_empty());

        let ab = divergence(&a, &b);
        let ba = divergence(&b, &a);
        prop_assert_eq!(ab.len(), ba.len());
        for (x, y) in ab.iter().zip(ba.iter()) {
            prop_assert_eq!(x.object_id, y.object_id);
            prop_assert_eq!(&x.missing_local, &y.missing_remote);
            prop_assert_eq!(&x.missing_remote, &y.missing_local);
            prop_assert_eq!(x.missing_count(), y.missing_count());
        }
    }

    #[test]
    fn reconcile_converges_in_scope_replicas_and_is_idempotent(
        seed in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        e1 in any::<[u8; 32]>(),
        e2 in any::<[u8; 32]>(),
        now in 1_000u64..=10_000_000u64,
    ) {
        prop_assume!(e1 != e2);
        let key = SigningKey::from_bytes(&seed);
        let mut r1 = make_replica("r1", "tenant-a", &[("alice", &key, "world")]);
        let mut r2 = make_replica("r2", "tenant-a", &[("alice", &key, "world")]);

        let h1 = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![],
            body: b"from-r1".to_vec(),
        }
        .encode();
        let h2 = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![],
            body: b"from-r2".to_vec(),
        }
        .encode();
        r1.produce(&sign_envelope(&key, "alice", "world", &h1, e1, now), now)
            .unwrap();
        r2.produce(&sign_envelope(&key, "alice", "world", &h2, e2, now), now)
            .unwrap();

        let cfg = SyncScopeConfig {
            scope: "world".to_owned(),
            trust_domain: "tenant-a".to_owned(),
            capacity: 100,
            retention: Some(600),
        };
        let ex1 = reconcile(&mut r1, &mut r2, &cfg, now);
        prop_assert!(!ex1.is_quiet());
        prop_assert_eq!(ex1.total_sent(), 2);
        prop_assert_eq!(ex1.total_withheld(), 0);
        prop_assert_eq!(ex1.forward.accepted_count(), 1);
        prop_assert_eq!(ex1.backward.accepted_count(), 1);
        prop_assert_eq!(r1.inventory(), r2.inventory());
        prop_assert!(r1.store().is_diverged(&object_id));
        prop_assert!(r2.store().is_diverged(&object_id));

        // Second reconciliation is quiet (idempotent)
        let ex2 = reconcile(&mut r1, &mut r2, &cfg, now);
        prop_assert!(ex2.is_quiet());
        prop_assert!(ex2.divergence.is_empty());
    }

    #[test]
    fn reconcile_withholds_outside_scope_trust_domain_and_expired_retention(
        seed in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        e1 in any::<[u8; 32]>(),
        now in 1_000u64..=10_000_000u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut r1 = make_replica("r1", "tenant-a", &[("alice", &key, "world")]);
        let mut r2 = make_replica("r2", "tenant-a", &[("alice", &key, "world")]);

        let h1 = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![],
            body: b"v1".to_vec(),
        }
        .encode();
        r1.produce(&sign_envelope(&key, "alice", "world", &h1, e1, now), now)
            .unwrap();

        // Wrong scope -> OutsideScope
        let wrong_scope = SyncScopeConfig {
            scope: "other".to_owned(),
            trust_domain: "tenant-a".to_owned(),
            capacity: 100,
            retention: Some(600),
        };
        let ex_scope = reconcile(&mut r1, &mut r2, &wrong_scope, now);
        prop_assert!(ex_scope.is_quiet());
        prop_assert_eq!(ex_scope.forward.offer.withheld, vec![(e1, Exclusion::OutsideScope)]);

        // Wrong trust domain -> CrossTrustDomain
        let wrong_domain = SyncScopeConfig {
            scope: "world".to_owned(),
            trust_domain: "tenant-b".to_owned(),
            capacity: 100,
            retention: Some(600),
        };
        let ex_domain = reconcile(&mut r1, &mut r2, &wrong_domain, now);
        prop_assert!(ex_domain.is_quiet());
        prop_assert_eq!(
            ex_domain.forward.offer.withheld,
            vec![(e1, Exclusion::CrossTrustDomain)]
        );

        // Expired retention -> ExpiredRetention
        let short_ret = SyncScopeConfig {
            scope: "world".to_owned(),
            trust_domain: "tenant-a".to_owned(),
            capacity: 100,
            retention: Some(10),
        };
        let ex_ret = reconcile(&mut r1, &mut r2, &short_ret, now + 10);
        prop_assert!(ex_ret.is_quiet());
        prop_assert_eq!(
            ex_ret.forward.offer.withheld,
            vec![(e1, Exclusion::ExpiredRetention)]
        );
    }

    #[test]
    fn reconcile_remembers_refusals_and_never_reoffers(
        seed in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        e1 in any::<[u8; 32]>(),
        now in 1_000u64..=10_000_000u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut r1 = make_replica("r1", "tenant-a", &[("alice", &key, "world")]);
        // r2 does not authorize alice
        let mut r2 = make_replica("r2", "tenant-a", &[]);

        let h1 = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![],
            body: b"v1".to_vec(),
        }
        .encode();
        r1.produce(&sign_envelope(&key, "alice", "world", &h1, e1, now), now)
            .unwrap();

        let cfg = SyncScopeConfig {
            scope: "world".to_owned(),
            trust_domain: "tenant-a".to_owned(),
            capacity: 100,
            retention: Some(600),
        };
        let ex1 = reconcile(&mut r1, &mut r2, &cfg, now);
        prop_assert_eq!(ex1.forward.rejected_count(), 1);
        prop_assert_eq!(r2.refused_count(), 1);
        prop_assert_eq!(r2.kept_count(), 0);

        let ex2 = reconcile(&mut r1, &mut r2, &cfg, now);
        prop_assert!(ex2.is_quiet());
        prop_assert_eq!(ex2.forward.offer.refused_by_remote, vec![e1]);
    }
}
