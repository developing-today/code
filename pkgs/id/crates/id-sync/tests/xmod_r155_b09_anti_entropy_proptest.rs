//! Property-based audit suite for `id-sync` slice B09 (`b09_anti_entropy`).
//!
//! Covers object digest determinism and sensitivity, inventory summary and
//! divergence set-algebra symmetry, bidirectional convergence and idempotence
//! across independent and conflicted objects, B08 scope/domain/retention
//! withholding, and permanent refusal suppression (Refs #10262).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b07_conflict_report::{ConflictStore, ObjectId, RetentionPolicy};
use id_sync::federation::slices::b08_sync_scope::{Exclusion, SyncScopeConfig};
use id_sync::federation::slices::b09_anti_entropy::{
    Inventory, Replica, diverged_objects, divergence, object_digest, reconcile,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, EventId, FreshnessWindow, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

const START: u64 = 20_000;
const WIDE: FreshnessWindow = FreshnessWindow {
    max_age: 1_000_000,
    max_future_skew: 60,
};
const RETENTION: RetentionPolicy = RetentionPolicy { retain_for: 3_600 };
const SHARED: &str = "sync";
const PRIVATE: &str = "private";
const DOMAIN_A: &str = "fleet-a";
const DOMAIN_B: &str = "fleet-b";

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn default_signers() -> Vec<SignerAuthorization> {
    [("alice", 11_u8), ("bob", 13_u8)]
        .iter()
        .map(|(id, seed)| SignerAuthorization {
            identity: (*id).to_owned(),
            verifying_key: signing_key(*seed).verifying_key().to_bytes(),
            scopes: [SHARED, PRIVATE].iter().map(|s| (*s).to_owned()).collect(),
        })
        .collect()
}

fn alice_only_signers() -> Vec<SignerAuthorization> {
    vec![SignerAuthorization {
        identity: "alice".to_owned(),
        verifying_key: signing_key(11_u8).verifying_key().to_bytes(),
        scopes: [SHARED, PRIVATE].iter().map(|s| (*s).to_owned()).collect(),
    }]
}

fn make_replica(name: &str, domain: &str, signers: Vec<SignerAuthorization>) -> Replica {
    Replica::new(name, domain, ConflictStore::new(signers, WIDE, RETENTION))
}

const fn obj_id(n: u8) -> ObjectId {
    [0xC0 | (n & 0x0F); 32]
}

fn ev_id(n: u32) -> EventId {
    let mut id = [0_u8; 32];
    id[..4].copy_from_slice(&n.wrapping_mul(0x85EB_CA6B).to_be_bytes());
    id[4..8].copy_from_slice(&n.to_be_bytes());
    id[31] = 0x55;
    id
}

fn b07_root_payload(object_id: ObjectId, body: &[u8]) -> Vec<u8> {
    let mut out = b"id-sync/b07-version/v1".to_vec();
    out.extend_from_slice(&object_id);
    out.push(0); // resolves = None
    out.extend_from_slice(&0_u32.to_be_bytes()); // 0 parents
    out.extend_from_slice(body);
    out
}

fn make_signed_root(
    signer_seed: u8,
    identity: &str,
    event_num: u32,
    object_num: u8,
    scope: &str,
    issued_at: u64,
) -> Envelope {
    let body = format!("r155-{event_num}");
    sign_envelope(
        &signing_key(signer_seed),
        identity,
        scope,
        &b07_root_payload(obj_id(object_num), body.as_bytes()),
        ev_id(event_num),
        issued_at,
    )
}

fn arb_inventory() -> impl Strategy<Value = Inventory> {
    prop::collection::btree_map(0_u8..8, prop::collection::btree_set(1_u32..32, 1..6), 0..7)
        .prop_map(|raw| {
            let mapped: BTreeMap<ObjectId, BTreeSet<EventId>> = raw
                .into_iter()
                .map(|(o, evs)| (obj_id(o), evs.into_iter().map(ev_id).collect()))
                .collect();
            Inventory::from_object_versions(mapped)
        })
}

proptest! {
    #[test]
    fn prop_object_digest_sensitivity_and_inventory_summary(
        obj_num in 0_u8..16,
        events in prop::collection::btree_set(1_u32..80, 0..8),
        extra in 81_u32..160,
    ) {
        let oid = obj_id(obj_num);
        let other_oid = obj_id((obj_num + 1) % 16);
        let set: BTreeSet<EventId> = events.into_iter().map(ev_id).collect();

        let digest_a = object_digest(&oid, &set);
        let digest_b = object_digest(&oid, &set);
        prop_assert_eq!(digest_a, digest_b);
        prop_assert_ne!(digest_a, object_digest(&other_oid, &set));

        let mut with_extra = set.clone();
        with_extra.insert(ev_id(extra));
        prop_assert_ne!(digest_a, object_digest(&oid, &with_extra));

        let mut map = BTreeMap::new();
        map.insert(oid, with_extra.clone());
        let inv = Inventory::from_object_versions(map);
        let summary = inv.summary();
        prop_assert_eq!(summary.len(), 1);
        prop_assert_eq!(summary.get(&oid).copied(), Some(object_digest(&oid, &with_extra)));
        prop_assert_eq!(inv.object_count(), 1);
        prop_assert_eq!(inv.version_count(), with_extra.len());
        prop_assert!(inv.contains(&ev_id(extra)));
    }

    #[test]
    fn prop_divergence_set_algebra_and_antisymmetry(
        local in arb_inventory(),
        remote in arb_inventory(),
    ) {
        prop_assert!(divergence(&local, &local).is_empty());

        let fwd = divergence(&local, &remote);
        let rev = divergence(&remote, &local);
        prop_assert_eq!(fwd.len(), rev.len());

        let summary_objs = diverged_objects(&local.summary(), &remote.summary());
        let div_objs: Vec<ObjectId> = fwd.iter().map(|d| d.object_id).collect();
        prop_assert_eq!(&summary_objs, &div_objs);
        prop_assert!(div_objs.windows(2).all(|w| w[0] < w[1]));

        for (f, r) in fwd.iter().zip(rev.iter()) {
            prop_assert_eq!(f.object_id, r.object_id);
            prop_assert_eq!(&f.missing_local, &r.missing_remote);
            prop_assert_eq!(&f.missing_remote, &r.missing_local);
            prop_assert_eq!(f.is_symmetric(), r.is_symmetric());
            prop_assert!(f.missing_count() > 0);
            prop_assert!(f.missing_local.windows(2).all(|w| w[0] < w[1]));
            prop_assert!(f.missing_remote.windows(2).all(|w| w[0] < w[1]));

            let ml: BTreeSet<EventId> = f.missing_local.iter().copied().collect();
            let mr: BTreeSet<EventId> = f.missing_remote.iter().copied().collect();
            prop_assert!(ml.is_disjoint(&mr));
        }
    }

    #[test]
    fn prop_reconcile_converges_and_is_idempotent_even_with_conflicts(
        alpha_events in prop::collection::vec((1_u32..40, 0_u8..4), 1..6),
        beta_events in prop::collection::vec((41_u32..80, 0_u8..4), 1..6),
    ) {
        let mut alpha = make_replica("alpha", DOMAIN_A, default_signers());
        let mut beta = make_replica("beta", DOMAIN_A, default_signers());
        let config = SyncScopeConfig::new(SHARED, DOMAIN_A);

        let mut seen_a = BTreeSet::new();
        for (ev, obj) in alpha_events {
            if seen_a.insert(ev) {
                let env = make_signed_root(11, "alice", ev, obj, SHARED, START);
                prop_assert!(alpha.produce(&env, START).is_ok());
            }
        }
        let mut seen_b = BTreeSet::new();
        for (ev, obj) in beta_events {
            if seen_b.insert(ev) {
                let env = make_signed_root(13, "bob", ev, obj, SHARED, START);
                prop_assert!(beta.produce(&env, START).is_ok());
            }
        }

        let ex1 = reconcile(&mut alpha, &mut beta, &config, START + 10);
        prop_assert_eq!(
            ex1.total_sent(),
            ex1.forward.offer.send_count() + ex1.backward.offer.send_count()
        );
        prop_assert_eq!(ex1.forward.rejected_count(), 0);
        prop_assert_eq!(ex1.backward.rejected_count(), 0);
        prop_assert_eq!(alpha.inventory(), beta.inventory());
        prop_assert_eq!(alpha.kept_count(), seen_a.len() + seen_b.len());
        prop_assert_eq!(beta.kept_count(), seen_a.len() + seen_b.len());

        // Second reconciliation must be completely quiet (fixpoint idempotence).
        let ex2 = reconcile(&mut alpha, &mut beta, &config, START + 20);
        prop_assert!(ex2.is_quiet());
        prop_assert_eq!(ex2.total_sent(), 0);
        prop_assert_eq!(ex2.diverged_object_count(), 0);
    }

    #[test]
    fn prop_reconcile_enforces_scope_domain_and_retention_withholding(
        ev_shared in 100_u32..200,
        ev_private in 201_u32..300,
        window in 50_u64..200,
        extra_elapsed in 0_u64..100,
    ) {
        let mut alpha = make_replica("alpha", DOMAIN_A, default_signers());
        let mut beta = make_replica("beta", DOMAIN_A, default_signers());

        let shared_env = make_signed_root(11, "alice", ev_shared, 1, SHARED, START);
        let private_env = make_signed_root(11, "alice", ev_private, 2, PRIVATE, START);
        prop_assert!(alpha.produce(&shared_env, START).is_ok());
        prop_assert!(alpha.produce(&private_env, START).is_ok());

        // 1. Private-scope version is withheld with OutsideScope while shared crosses.
        let cfg_scope = SyncScopeConfig::new(SHARED, DOMAIN_A);
        let ex_scope = reconcile(&mut alpha, &mut beta, &cfg_scope, START + 5);
        prop_assert_eq!(ex_scope.forward.offer.send, vec![ev_id(ev_shared)]);
        prop_assert_eq!(
            ex_scope.forward.offer.withheld,
            vec![(ev_id(ev_private), Exclusion::OutsideScope)]
        );
        prop_assert!(beta.inventory().contains(&ev_id(ev_shared)));
        prop_assert!(!beta.inventory().contains(&ev_id(ev_private)));

        // 2. Expired retention withholds the shared version from a fresh peer.
        let mut gamma = make_replica("gamma", DOMAIN_A, default_signers());
        let cfg_ret = SyncScopeConfig::new(SHARED, DOMAIN_A).with_retention(window);
        let ex_ret = reconcile(&mut alpha, &mut gamma, &cfg_ret, START + window + extra_elapsed);
        prop_assert!(ex_ret.is_quiet());
        prop_assert!(
            ex_ret
                .forward
                .offer
                .withheld
                .contains(&(ev_id(ev_shared), Exclusion::ExpiredRetention))
        );

        // 3. Cross-tenant replica withholds with TenantBoundary.
        let mut foreign = make_replica("foreign", DOMAIN_B, default_signers());
        let foreign_env = make_signed_root(13, "bob", ev_shared + 500, 3, SHARED, START);
        prop_assert!(foreign.produce(&foreign_env, START).is_ok());
        let ex_dom = reconcile(&mut foreign, &mut gamma, &cfg_scope, START + 5);
        prop_assert!(ex_dom.is_quiet());
        prop_assert_eq!(
            ex_dom.forward.offer.withheld,
            vec![(ev_id(ev_shared + 500), Exclusion::TenantBoundary)]
        );
    }

    #[test]
    fn prop_refused_versions_are_permanently_suppressed(
        bob_ev in 400_u32..600,
        alice_ev in 601_u32..800,
    ) {
        let mut alpha = make_replica("alpha", DOMAIN_A, default_signers());
        let mut beta = make_replica("beta", DOMAIN_A, alice_only_signers());
        let config = SyncScopeConfig::new(SHARED, DOMAIN_A);

        let bob_env = make_signed_root(13, "bob", bob_ev, 1, SHARED, START);
        let alice_env = make_signed_root(11, "alice", alice_ev, 2, SHARED, START);
        prop_assert!(alpha.produce(&bob_env, START).is_ok());
        prop_assert!(alpha.produce(&alice_env, START).is_ok());

        // First reconciliation: bob's version is rejected by beta (unauthorized signer),
        // alice's version is accepted.
        let ex1 = reconcile(&mut alpha, &mut beta, &config, START + 5);
        prop_assert_eq!(ex1.forward.accepted_count(), 1);
        prop_assert_eq!(ex1.forward.rejected_count(), 1);
        prop_assert_eq!(beta.refused_count(), 1);
        prop_assert!(beta.refused().contains_key(&ev_id(bob_ev)));

        // Direct duplicate receive of an already-refused version stays refused.
        prop_assert!(
            beta.receive(IngressPath::Internal, &bob_env, "alpha", START + 6)
                .is_err()
        );

        // Second reconciliation: bob's version is never re-offered.
        let ex2 = reconcile(&mut alpha, &mut beta, &config, START + 10);
        prop_assert!(ex2.is_quiet());
        prop_assert_eq!(ex2.forward.offer.refused_count(), 1);
        prop_assert_eq!(ex2.forward.offer.refused_by_remote, vec![ev_id(bob_ev)]);
    }
}
