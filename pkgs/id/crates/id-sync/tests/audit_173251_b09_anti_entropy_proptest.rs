//! Property-based audit suite for `id_sync::federation::slices::b09_anti_entropy`
//! (Run 85, seed `895a2a70f9f6c27d`, `Refs #4406`, `Refs #20785`).
//!
//! Covers:
//! - `object_digest()` determinism and strict sensitivity to object ID and
//!   version-set membership.
//! - `Inventory::summary()`, `diverged_objects()`, and `divergence()` exact
//!   set-difference antisymmetry (`local vs remote` mirrors `remote vs local`)
//!   and ascending sort order.
//! - End-to-end `Replica::produce()` + `reconcile()` convergence: after one
//!   reconciliation round between two replicas with disjoint signed versions in
//!   the same scope/trust domain, both inventories match and a second
//!   `reconcile()` is quiet (`is_quiet() == true`, `total_sent() == 0`).
//! - Scope/trust-domain withholding: versions outside `SyncScopeConfig` are
//!   withheld (never sent) and reported in `offer.withheld`.
//! - Permanent refusal memory: a version rejected by a receiver's gate is
//!   recorded in `refused()` and skipped (`refused_by_remote`) on subsequent
//!   reconciliation rounds.

#![allow(clippy::unwrap_used, clippy::expect_used)]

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

fn arb_id32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,10}"
}

fn make_auth(sk: &SigningKey, identity: &str, scopes: &[&str]) -> SignerAuthorization {
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: sk.verifying_key().to_bytes(),
        scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
    }
}

fn make_replica(
    name: &str,
    domain: &str,
    auths: Vec<SignerAuthorization>,
) -> Replica {
    let freshness = FreshnessWindow {
        max_age: 1_000,
        max_future_skew: 60,
    };
    let store = ConflictStore::new(auths, freshness, RetentionPolicy { retain_for: 1_000 });
    Replica::new(name, domain, store)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn object_digest_and_inventory_divergence_are_antisymmetric_and_sorted(
        obj_a in arb_id32(),
        obj_b in arb_id32(),
        ids_a in prop::collection::btree_set(arb_id32(), 0..=5),
        ids_b in prop::collection::btree_set(arb_id32(), 0..=5),
    ) {
        prop_assert_eq!(INVENTORY_DOMAIN, b"id-sync/b09-inventory/v1");
        prop_assert_eq!(object_digest(&obj_a, &ids_a), object_digest(&obj_a, &ids_a));
        if obj_a != obj_b {
            prop_assert_ne!(object_digest(&obj_a, &ids_a), object_digest(&obj_b, &ids_a));
        }

        let mut map_l = BTreeMap::new();
        map_l.insert(obj_a, ids_a.clone());
        let mut map_r = BTreeMap::new();
        map_r.insert(obj_a, ids_b.clone());
        map_r.insert(obj_b, ids_b.clone());

        let inv_l = Inventory::from_object_versions(map_l);
        let inv_r = Inventory::from_object_versions(map_r);

        prop_assert_eq!(inv_l.object_count(), 1);
        prop_assert_eq!(inv_l.version_count(), ids_a.len());
        prop_assert_eq!(inv_l.is_empty(), false);

        let d_lr = divergence(&inv_l, &inv_r);
        let d_rl = divergence(&inv_r, &inv_l);

        // Strictly ascending by object_id.
        prop_assert!(d_lr.windows(2).all(|w| w[0].object_id < w[1].object_id));
        prop_assert_eq!(
            diverged_objects(&inv_l.summary(), &inv_r.summary()),
            d_lr.iter().map(|d| d.object_id).collect::<Vec<_>>()
        );

        // Exact directional antisymmetry.
        prop_assert_eq!(d_lr.len(), d_rl.len());
        for (a, b) in d_lr.iter().zip(d_rl.iter()) {
            prop_assert_eq!(a.object_id, b.object_id);
            prop_assert_eq!(&a.missing_local, &b.missing_remote);
            prop_assert_eq!(&a.missing_remote, &b.missing_local);
            prop_assert_eq!(a.missing_count(), a.missing_local.len() + a.missing_remote.len());
            prop_assert_eq!(a.is_symmetric(), a.missing_local.len() == a.missing_remote.len());
        }
    }

    #[test]
    fn reconcile_converges_disjoint_in_scope_versions_and_is_quiet_on_repeat(
        scope in arb_ident(),
        domain in arb_ident(),
        seed in arb_id32(),
        obj_id in arb_id32(),
        ev1 in arb_id32(),
        ev2 in arb_id32(),
    ) {
        prop_assume!(ev1 != ev2);
        let sk = SigningKey::from_bytes(&seed);
        let auth = make_auth(&sk, "writer", &[&scope]);
        let mut r1 = make_replica("node-1", &domain, vec![auth.clone()]);
        let mut r2 = make_replica("node-2", &domain, vec![auth]);

        let now = 500u64;
        let payload1 = VersionHeader {
            object_id: obj_id,
            resolves: None,
            parents: Vec::new(),
            body: b"v1".to_vec(),
        }
        .encode();
        let payload2 = VersionHeader {
            object_id: obj_id,
            resolves: None,
            parents: Vec::new(),
            body: b"v2".to_vec(),
        }
        .encode();

        let env1 = sign_envelope(&sk, "writer", &scope, &payload1, ev1, now);
        let env2 = sign_envelope(&sk, "writer", &scope, &payload2, ev2, now);
        r1.produce(&env1, now).unwrap();
        r2.produce(&env2, now).unwrap();

        let cfg = SyncScopeConfig::new(&scope, &domain);
        let ex1 = reconcile(&mut r1, &mut r2, &cfg, now);
        prop_assert!(!ex1.is_quiet());
        prop_assert_eq!(ex1.total_sent(), 2);
        prop_assert_eq!(ex1.total_withheld(), 0);
        prop_assert_eq!(ex1.forward.accepted_count(), 1);
        prop_assert_eq!(ex1.backward.accepted_count(), 1);
        prop_assert_eq!(ex1.forward.rejected_count(), 0);
        prop_assert_eq!(ex1.backward.rejected_count(), 0);
        prop_assert_eq!(r1.inventory(), r2.inventory());
        prop_assert_eq!(r1.kept_count(), 2);
        prop_assert_eq!(r2.kept_count(), 2);

        // Second reconciliation is completely quiet.
        let ex2 = reconcile(&mut r1, &mut r2, &cfg, now);
        prop_assert!(ex2.is_quiet());
        prop_assert_eq!(ex2.total_sent(), 0);
        prop_assert_eq!(ex2.diverged_object_count(), 0);
    }

    #[test]
    fn out_of_scope_versions_are_withheld_and_refusals_are_remembered(
        scope in arb_ident(),
        other_scope in arb_ident(),
        domain in arb_ident(),
        seed in arb_id32(),
        obj_id in arb_id32(),
        ev_oob in arb_id32(),
        ev_refused in arb_id32(),
    ) {
        prop_assume!(scope != other_scope);
        prop_assume!(ev_oob != ev_refused);

        let sk = SigningKey::from_bytes(&seed);
        let auth_both = make_auth(&sk, "writer", &[&scope, &other_scope]);
        let mut r1 = make_replica("node-1", &domain, vec![auth_both]);
        // r2 does NOT authorize `sk`, so any version offered to r2 will be refused by its gate.
        let mut r2 = make_replica("node-2", &domain, Vec::new());

        let now = 500u64;
        let payload = VersionHeader {
            object_id: obj_id,
            resolves: None,
            parents: Vec::new(),
            body: b"body".to_vec(),
        }
        .encode();

        let env_oob = sign_envelope(&sk, "writer", &other_scope, &payload, ev_oob, now);
        let env_in = sign_envelope(&sk, "writer", &scope, &payload, ev_refused, now);
        r1.produce(&env_oob, now).unwrap();
        r1.produce(&env_in, now).unwrap();

        let cfg = SyncScopeConfig::new(&scope, &domain);
        let ex1 = reconcile(&mut r1, &mut r2, &cfg, now);
        // env_oob is withheld (OutsideScope), env_in is sent and refused by r2.
        prop_assert_eq!(ex1.forward.offer.withheld_count(), 1);
        prop_assert_eq!(ex1.forward.offer.withheld[0], (ev_oob, Exclusion::OutsideScope));
        prop_assert_eq!(ex1.forward.offer.send_count(), 1);
        prop_assert_eq!(ex1.forward.rejected_count(), 1);
        prop_assert_eq!(r2.refused_count(), 1);
        prop_assert!(r2.refused().contains_key(&ev_refused));

        // Second round skips ev_refused (remembered in refused_by_remote) and stays quiet.
        let ex2 = reconcile(&mut r1, &mut r2, &cfg, now);
        prop_assert!(ex2.is_quiet());
        prop_assert_eq!(ex2.forward.offer.refused_count(), 1);
        prop_assert_eq!(ex2.forward.offer.refused_by_remote, vec![ev_refused]);
    }
}
