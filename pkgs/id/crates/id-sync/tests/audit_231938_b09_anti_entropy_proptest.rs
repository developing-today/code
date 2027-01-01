//! Property-based invariants for `federation::slices::b09_anti_entropy`.
//!
//! Covers `object_digest` determinism and sensitivity, `Inventory` accounting,
//! antisymmetry of `divergence` vs `diverged_objects`, `ObjectDivergence`
//! symmetry/count invariants, and end-to-end `Replica` + `reconcile`
//! convergence, idempotency, and out-of-scope withholding.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore, ObjectId, RetentionPolicy, VersionHeader,
};
use id_sync::federation::slices::b08_sync_scope::SyncScopeConfig;
use id_sync::federation::slices::b09_anti_entropy::{
    INVENTORY_DOMAIN, Inventory, ObjectDivergence, Offer, Replica, diverged_objects, divergence,
    object_digest, reconcile,
};
use id_sync::federation::slices::b32_ingest_gate::{
    EventId, FreshnessWindow, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = [u8; 32]> {
    (0u8..8).prop_map(|b| [b; 32])
}

fn arb_inventory() -> impl Strategy<Value = Inventory> {
    prop::collection::btree_map(
        arb_id(),
        prop::collection::btree_set(any::<[u8; 32]>(), 1..5),
        0..6,
    )
    .prop_map(Inventory::from_object_versions)
}

fn make_replica(
    name: &str,
    trust_domain: &str,
    signing_key: &SigningKey,
    scopes: &[&str],
) -> Replica {
    let scope_set: BTreeSet<String> = scopes.iter().map(|s| (*s).to_owned()).collect();
    let auth = SignerAuthorization {
        identity: "alice".to_owned(),
        verifying_key: signing_key.verifying_key().to_bytes(),
        scopes: scope_set,
    };
    let store = ConflictStore::new(
        vec![auth],
        FreshnessWindow {
            max_age: 1_000,
            max_future_skew: 100,
        },
        RetentionPolicy { retain_for: 500 },
    );
    Replica::new(name, trust_domain, store)
}

proptest! {
    #[test]
    fn object_digest_is_deterministic_and_sensitive(
        obj_a in any::<[u8; 32]>(),
        obj_b in any::<[u8; 32]>(),
        versions in prop::collection::btree_set(any::<[u8; 32]>(), 0..6),
        extra in any::<[u8; 32]>(),
    ) {
        let d1 = object_digest(&obj_a, &versions);
        let d2 = object_digest(&obj_a, &versions);
        prop_assert_eq!(d1, d2);

        if obj_a != obj_b {
            prop_assert_ne!(d1, object_digest(&obj_b, &versions));
        }

        if !versions.contains(&extra) {
            let mut extended = versions;
            extended.insert(extra);
            prop_assert_ne!(d1, object_digest(&obj_a, &extended));
        }
    }

    #[test]
    fn inventory_counts_summary_and_contains_match_map(
        map in prop::collection::btree_map(
            any::<[u8; 32]>(),
            prop::collection::btree_set(any::<[u8; 32]>(), 1..5),
            0..6,
        ),
    ) {
        let expected_objects = map.len();
        let expected_versions: usize = map.values().map(BTreeSet::len).sum();
        let inv = Inventory::from_object_versions(map.clone());

        prop_assert_eq!(inv.object_count(), expected_objects);
        prop_assert_eq!(inv.version_count(), expected_versions);
        prop_assert_eq!(inv.is_empty(), expected_objects == 0);
        prop_assert_eq!(inv.summary().len(), expected_objects);
        prop_assert_eq!(inv.objects().count(), expected_objects);

        for (obj, vers) in &map {
            prop_assert_eq!(inv.versions(obj), Some(vers));
            for ev in vers {
                prop_assert!(inv.contains(ev));
            }
        }
    }

    #[test]
    fn divergence_is_antisymmetric_and_matches_diverged_objects(
        left in arb_inventory(),
        right in arb_inventory(),
    ) {
        prop_assert!(divergence(&left, &left).is_empty());

        let fwd = divergence(&left, &right);
        let rev = divergence(&right, &left);

        let fwd_ids: Vec<ObjectId> = fwd.iter().map(|d| d.object_id).collect();
        let rev_ids: Vec<ObjectId> = rev.iter().map(|d| d.object_id).collect();
        let summary_ids = diverged_objects(&left.summary(), &right.summary());

        prop_assert_eq!(&fwd_ids, &rev_ids);
        prop_assert_eq!(&fwd_ids, &summary_ids);

        for (f, r) in fwd.iter().zip(rev.iter()) {
            prop_assert_eq!(f.object_id, r.object_id);
            prop_assert_eq!(&f.missing_local, &r.missing_remote);
            prop_assert_eq!(&f.missing_remote, &r.missing_local);
            prop_assert_eq!(f.missing_count(), f.missing_local.len() + f.missing_remote.len());
            // is_symmetric is defined (b09_anti_entropy.rs) as both sides
            // missing the same number of versions.
            prop_assert_eq!(
                f.is_symmetric(),
                f.missing_local.len() == f.missing_remote.len()
            );
        }
    }

    #[test]
    fn reconcile_converges_in_scope_replicas_and_second_pass_is_quiet(
        seed in any::<[u8; 32]>(),
        left_events in prop::collection::vec((arb_id(), any::<[u8; 32]>(), prop::collection::vec(any::<u8>(), 0..32)), 1..4),
        right_events in prop::collection::vec((arb_id(), any::<[u8; 32]>(), prop::collection::vec(any::<u8>(), 0..32)), 1..4),
    ) {
        let signing_key = SigningKey::from_bytes(&seed);
        let mut left = make_replica("left", "tenant-a", &signing_key, &["world/sync"]);
        let mut right = make_replica("right", "tenant-a", &signing_key, &["world/sync"]);
        let config = SyncScopeConfig::new("world/sync", "tenant-a");
        let now = 500;

        for (obj_id, ev_id, body) in &left_events {
            let header = VersionHeader {
                object_id: *obj_id,
                resolves: None,
                parents: Vec::new(),
                body: body.clone(),
            };
            let env = sign_envelope(&signing_key, "alice", "world/sync", &header.encode(), *ev_id, now);
            let _ = left.produce(&env, now);
        }
        for (obj_id, ev_id, body) in &right_events {
            let header = VersionHeader {
                object_id: *obj_id,
                resolves: None,
                parents: Vec::new(),
                body: body.clone(),
            };
            let env = sign_envelope(&signing_key, "alice", "world/sync", &header.encode(), *ev_id, now);
            let _ = right.produce(&env, now);
        }

        let first = reconcile(&mut left, &mut right, &config, now);
        prop_assert_eq!(first.total_withheld(), 0);
        prop_assert!(divergence(&left.inventory(), &right.inventory()).is_empty());
        prop_assert_eq!(left.kept_count(), right.kept_count());

        let second = reconcile(&mut left, &mut right, &config, now);
        prop_assert!(second.is_quiet());
        prop_assert_eq!(second.total_sent(), 0);
        prop_assert_eq!(second.total_withheld(), 0);
        prop_assert_eq!(second.diverged_object_count(), 0);
    }
}

#[test]
fn reconcile_withholds_out_of_scope_versions_and_empty_boundaries() {
    assert!(!INVENTORY_DOMAIN.is_empty());
    let empty_offer = Offer::default();
    assert!(empty_offer.is_empty());
    assert_eq!(empty_offer.send_count(), 0);
    assert_eq!(empty_offer.withheld_count(), 0);
    assert_eq!(empty_offer.refused_count(), 0);

    let empty_div = ObjectDivergence {
        object_id: [0u8; 32],
        missing_local: Vec::new(),
        missing_remote: Vec::new(),
    };
    assert_eq!(empty_div.missing_count(), 0);
    // Equal (zero) missing counts on both sides: symmetric by definition.
    assert!(empty_div.is_symmetric());

    let signing_key = SigningKey::from_bytes(&[42u8; 32]);
    let mut left = make_replica("left", "tenant-a", &signing_key, &["world/private"]);
    let mut right = make_replica("right", "tenant-a", &signing_key, &["world/private"]);
    let header = VersionHeader {
        object_id: [1u8; 32],
        resolves: None,
        parents: Vec::new(),
        body: b"secret".to_vec(),
    };
    let ev_id: EventId = [9u8; 32];
    let env = sign_envelope(
        &signing_key,
        "alice",
        "world/private",
        &header.encode(),
        ev_id,
        100,
    );
    assert!(left.produce(&env, 100).is_ok());

    let sync_other_scope = SyncScopeConfig::new("world/public", "tenant-a");
    let exchange = reconcile(&mut left, &mut right, &sync_other_scope, 100);
    assert_eq!(exchange.total_sent(), 0);
    assert_eq!(exchange.total_withheld(), 1);
    assert_eq!(right.kept_count(), 0);
    assert_eq!(exchange.forward.accepted_count(), 0);
    assert_eq!(exchange.forward.rejected_count(), 0);
}
