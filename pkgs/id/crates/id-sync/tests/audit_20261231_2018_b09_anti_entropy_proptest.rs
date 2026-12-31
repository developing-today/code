//! Property-based audit suite for `id_sync::federation::slices::b09_anti_entropy`:
//! `INVENTORY_DOMAIN` and order-independent `object_digest` invariants,
//! B08 scope/tenant/retention withholding during `reconcile`, permanent refusal
//! memory (never re-offering rejected versions), S1.38 conflict isolation (conflicts
//! on one object never block unrelated objects), out-of-order parent/child arrival
//! convergence, and `Offer`/`Transfer`/`Exchange` counter identities.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore, RetentionPolicy, VersionHeader,
};
use id_sync::federation::slices::b08_sync_scope::{Exclusion, SyncScopeConfig};
use id_sync::federation::slices::b09_anti_entropy::{
    INVENTORY_DOMAIN, Inventory, ObjectDivergence, Refusal, Replica, diverged_objects, divergence,
    object_digest, reconcile,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn make_replica(
    name: &str,
    trust_domain: &str,
    signers: &[(&str, &SigningKey, &[&str])],
) -> Replica {
    let auths: Vec<SignerAuthorization> = signers
        .iter()
        .map(|(id, key, scopes)| SignerAuthorization {
            identity: (*id).to_owned(),
            verifying_key: key.verifying_key().to_bytes(),
            scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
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
    Replica::new(name, trust_domain, store)
}

#[test]
fn inventory_domain_constant_matches_spec_and_empty_inventory_is_well_formed() {
    assert_eq!(INVENTORY_DOMAIN, b"id-sync/b09-inventory/v1");
    let empty = Inventory::default();
    assert!(empty.is_empty());
    assert_eq!(empty.object_count(), 0);
    assert_eq!(empty.version_count(), 0);
    assert_eq!(empty.objects().count(), 0);
    assert!(empty.summary().is_empty());
    assert!(!empty.contains(&[0u8; 32]));
}

proptest! {
    #[test]
    fn object_digest_and_inventory_queries_are_order_independent_and_exact(
        obj_id in any::<[u8; 32]>(),
        events in prop::collection::vec(any::<[u8; 32]>(), 1..=8),
    ) {
        let forward: BTreeSet<[u8; 32]> = events.iter().copied().collect();
        let reverse: BTreeSet<[u8; 32]> = events.iter().rev().copied().collect();
        prop_assert_eq!(object_digest(&obj_id, &forward), object_digest(&obj_id, &reverse));

        let mut map = BTreeMap::new();
        map.insert(obj_id, forward.clone());
        let inv = Inventory::from_object_versions(map);

        prop_assert!(!inv.is_empty());
        prop_assert_eq!(inv.object_count(), 1);
        prop_assert_eq!(inv.version_count(), forward.len());
        prop_assert_eq!(inv.versions(&obj_id), Some(&forward));
        for ev in &forward {
            prop_assert!(inv.contains(ev));
        }

        let summary = inv.summary();
        prop_assert_eq!(summary.get(&obj_id), Some(&object_digest(&obj_id, &forward)));
        prop_assert!(diverged_objects(&summary, &summary).is_empty());
    }

    #[test]
    fn reconcile_withholds_outside_scope_tenant_and_expired_retention_versions(
        seed in any::<[u8; 32]>(),
        obj_id in any::<[u8; 32]>(),
        ev_id in any::<[u8; 32]>(),
        body in prop::collection::vec(any::<u8>(), 1..=16),
        admitted_at in 1_000u64..50_000u64,
        retention in 10u64..500u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let signers = [("alice", &key, &["notes", "other"][..])];

        let mut alpha = make_replica("alpha", "team-a", &signers);
        let mut beta = make_replica("beta", "team-a", &signers);

        let hdr = VersionHeader {
            object_id: obj_id,
            resolves: None,
            parents: Vec::new(),
            body,
        };
        let env = sign_envelope(&key, "alice", "other", &hdr.encode(), ev_id, admitted_at);
        alpha.produce(&env, admitted_at).expect("alpha produce");

        // 1. Wrong scope => OutsideScope withheld, nothing sent.
        let wrong_scope_cfg = SyncScopeConfig::new("notes", "team-a");
        let ex_scope = reconcile(&mut alpha, &mut beta, &wrong_scope_cfg, admitted_at);
        prop_assert!(ex_scope.is_quiet());
        prop_assert_eq!(ex_scope.total_sent(), 0);
        prop_assert_eq!(ex_scope.total_withheld(), 1);
        prop_assert_eq!(ex_scope.forward.offer.withheld.as_slice(), &[(ev_id, Exclusion::OutsideScope)]);
        prop_assert!(beta.inventory().is_empty());

        // 2. Wrong trust domain => TenantBoundary withheld, nothing sent.
        let wrong_tenant_cfg = SyncScopeConfig::new("other", "team-b");
        let ex_tenant = reconcile(&mut alpha, &mut beta, &wrong_tenant_cfg, admitted_at);
        prop_assert!(ex_tenant.is_quiet());
        prop_assert_eq!(ex_tenant.forward.offer.withheld.as_slice(), &[(ev_id, Exclusion::TenantBoundary)]);
        prop_assert!(beta.inventory().is_empty());

        // 3. Past retention boundary => ExpiredRetention withheld, nothing sent.
        let expired_cfg = SyncScopeConfig::new("other", "team-a").with_retention(retention);
        let ex_expired = reconcile(&mut alpha, &mut beta, &expired_cfg, admitted_at + retention);
        prop_assert!(ex_expired.is_quiet());
        prop_assert_eq!(ex_expired.forward.offer.withheld.as_slice(), &[(ev_id, Exclusion::ExpiredRetention)]);
        prop_assert!(beta.inventory().is_empty());
    }

    #[test]
    fn reconcile_remembers_refusals_and_never_reoffers_rejected_versions(
        seed_a in any::<[u8; 32]>(),
        obj_id in any::<[u8; 32]>(),
        ev_id in any::<[u8; 32]>(),
        body in prop::collection::vec(any::<u8>(), 1..=16),
        now in 1_000u64..50_000u64,
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        // Alpha authorizes alice; beta does NOT authorize alice.
        let mut alpha = make_replica("alpha", "team-a", &[("alice", &key_a, &["notes"][..])]);
        let mut beta = make_replica("beta", "team-a", &[]);

        let hdr = VersionHeader {
            object_id: obj_id,
            resolves: None,
            parents: Vec::new(),
            body,
        };
        let env = sign_envelope(&key_a, "alice", "notes", &hdr.encode(), ev_id, now);
        alpha.produce(&env, now).expect("alpha produce");
        prop_assert_eq!(alpha.kept_count(), 1);
        prop_assert_eq!(alpha.refused_count(), 0);

        let cfg = SyncScopeConfig::new("notes", "team-a");
        let first = reconcile(&mut alpha, &mut beta, &cfg, now);
        prop_assert!(!first.is_quiet());
        prop_assert_eq!(first.forward.offer.send_count(), 1);
        prop_assert_eq!(first.forward.accepted_count(), 0);
        prop_assert_eq!(first.forward.rejected_count(), 1);
        prop_assert_eq!(beta.refused_count(), 1);
        prop_assert!(matches!(beta.refused().get(&ev_id), Some(Refusal::Ingest(_))));

        // Second reconcile remembers the refusal and skips re-sending.
        let second = reconcile(&mut alpha, &mut beta, &cfg, now);
        prop_assert!(second.is_quiet());
        prop_assert_eq!(second.total_sent(), 0);
        prop_assert_eq!(second.forward.offer.refused_count(), 1);
        prop_assert_eq!(second.forward.offer.refused_by_remote.as_slice(), &[ev_id]);
        prop_assert_eq!(second.diverged_object_count(), 1);
    }

    #[test]
    fn unresolved_conflict_never_blocks_unrelated_object_sync(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        obj_conflict in any::<[u8; 32]>(),
        obj_clean_a in any::<[u8; 32]>(),
        obj_clean_b in any::<[u8; 32]>(),
        ev_ca in any::<[u8; 32]>(),
        ev_cb in any::<[u8; 32]>(),
        ev_clean_a in any::<[u8; 32]>(),
        ev_clean_b in any::<[u8; 32]>(),
        now in 1_000u64..50_000u64,
    ) {
        prop_assume!(obj_conflict != obj_clean_a && obj_conflict != obj_clean_b && obj_clean_a != obj_clean_b);
        let evs: BTreeSet<[u8; 32]> = [ev_ca, ev_cb, ev_clean_a, ev_clean_b].into_iter().collect();
        prop_assume!(evs.len() == 4);

        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let signers = [
            ("alice", &key_a, &["notes"][..]),
            ("bob", &key_b, &["notes"][..]),
        ];

        let mut alpha = make_replica("alpha", "team-a", &signers);
        let mut beta = make_replica("beta", "team-a", &signers);

        let mk_hdr = |object_id: [u8; 32], tag: u8| VersionHeader {
            object_id,
            resolves: None,
            parents: Vec::new(),
            body: vec![tag, tag.wrapping_add(1)],
        };

        // Concurrent conflicting roots on obj_conflict, plus independent clean objects.
        alpha
            .produce(&sign_envelope(&key_a, "alice", "notes", &mk_hdr(obj_conflict, 1).encode(), ev_ca, now), now)
            .expect("alpha conflict");
        alpha
            .produce(&sign_envelope(&key_a, "alice", "notes", &mk_hdr(obj_clean_a, 2).encode(), ev_clean_a, now), now)
            .expect("alpha clean");
        beta
            .produce(&sign_envelope(&key_b, "bob", "notes", &mk_hdr(obj_conflict, 3).encode(), ev_cb, now), now)
            .expect("beta conflict");
        beta
            .produce(&sign_envelope(&key_b, "bob", "notes", &mk_hdr(obj_clean_b, 4).encode(), ev_clean_b, now), now)
            .expect("beta clean");

        let cfg = SyncScopeConfig::new("notes", "team-a");
        let ex1 = reconcile(&mut alpha, &mut beta, &cfg, now);

        // Counter identities.
        prop_assert_eq!(ex1.total_sent(), ex1.forward.offer.send_count() + ex1.backward.offer.send_count());
        prop_assert_eq!(ex1.total_withheld(), ex1.forward.offer.withheld_count() + ex1.backward.offer.withheld_count());
        prop_assert_eq!(ex1.forward.accepted_count() + ex1.forward.rejected_count(), ex1.forward.outcomes.len());
        prop_assert_eq!(ex1.backward.accepted_count() + ex1.backward.rejected_count(), ex1.backward.outcomes.len());
        prop_assert_eq!(ex1.diverged_object_count(), ex1.divergence.len());
        prop_assert_eq!(ex1.total_sent(), 4);
        prop_assert_eq!(ex1.forward.accepted_count(), 2);
        prop_assert_eq!(ex1.backward.accepted_count(), 2);

        // Both replicas now agree on all three objects including both clean objects.
        prop_assert_eq!(alpha.inventory(), beta.inventory());
        prop_assert!(alpha.inventory().contains(&ev_clean_b));
        prop_assert!(beta.inventory().contains(&ev_clean_a));

        // Second reconcile is completely quiet with zero divergence.
        let ex2 = reconcile(&mut alpha, &mut beta, &cfg, now);
        prop_assert!(ex2.is_quiet());
        prop_assert!(ex2.divergence.is_empty());
        prop_assert_eq!(ex2.total_sent(), 0);
    }

    #[test]
    fn out_of_order_parent_child_reconcile_converges_and_report_drops_preserve_inventory(
        seed in any::<[u8; 32]>(),
        obj_id in any::<[u8; 32]>(),
        ev_parent in any::<[u8; 32]>(),
        ev_child in any::<[u8; 32]>(),
        now in 1_000u64..50_000u64,
    ) {
        prop_assume!(ev_parent != ev_child);
        let key = SigningKey::from_bytes(&seed);
        let signers = [("alice", &key, &["notes"][..])];

        let mut alpha = make_replica("alpha", "team-a", &signers);
        let mut beta = make_replica("beta", "team-a", &signers);

        let parent_hdr = VersionHeader {
            object_id: obj_id,
            resolves: None,
            parents: Vec::new(),
            body: vec![1, 2, 3],
        };
        let child_hdr = VersionHeader {
            object_id: obj_id,
            resolves: None,
            parents: vec![ev_parent],
            body: vec![4, 5, 6],
        };

        let parent_env = sign_envelope(&key, "alice", "notes", &parent_hdr.encode(), ev_parent, now);
        let child_env = sign_envelope(&key, "alice", "notes", &child_hdr.encode(), ev_child, now);

        // Alpha holds parent; beta receives child first (held for missing parent).
        alpha.produce(&parent_env, now).expect("alpha parent");
        beta.produce(&child_env, now).expect("beta child held");
        prop_assert!(beta.store().is_held(&ev_child));

        let cfg = SyncScopeConfig::new("notes", "team-a");
        let ex = reconcile(&mut alpha, &mut beta, &cfg, now);
        prop_assert_eq!(ex.total_sent(), 2);
        prop_assert_eq!(alpha.inventory(), beta.inventory());
        prop_assert!(!beta.store().is_held(&ev_child));
        prop_assert!(beta.store().version(&ev_child).is_some());
        prop_assert!(alpha.store().version(&ev_child).is_some());

        // Report maintenance helpers do not disturb kept versions.
        let before = beta.inventory();
        prop_assert_eq!(beta.drop_reports(&BTreeSet::new()), 0);
        let _ = beta.expire_reports(now + 10_000);
        prop_assert_eq!(beta.inventory(), before);
        prop_assert_eq!(alpha.name(), "alpha");
        prop_assert!(alpha.envelope(&ev_parent).is_some());
        prop_assert!(divergence(&alpha.inventory(), &beta.inventory()).is_empty());

        let div_sample = ObjectDivergence {
            object_id: obj_id,
            missing_local: vec![ev_parent],
            missing_remote: vec![ev_child],
        };
        prop_assert_eq!(div_sample.missing_count(), 2);
        prop_assert!(div_sample.is_symmetric());
    }
}
