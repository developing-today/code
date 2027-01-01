//! Property-based audit tests for `id_sync::federation::slices::b09_anti_entropy`.
//!
//! Producer batch: `id-sync-audit-123926-b09-anti-entropy-v1`
//! Base SHA: `1a96a967a20f90cba5a394d784551d2b43d36dd1`
//! Refs #10262, Refs #4406, Refs #25105

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore, ObjectId, RetentionPolicy, VersionHeader,
};
use id_sync::federation::slices::b08_sync_scope::{Exclusion, SyncScopeConfig};
use id_sync::federation::slices::b09_anti_entropy::{
    Inventory, Replica, diverged_objects, divergence, object_digest, reconcile,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, EventId, FreshnessWindow, IngressPath, LogicalTime, SignerAuthorization,
    payload_digest, sign_envelope,
};
use proptest::prelude::*;

fn arb_inventory() -> impl Strategy<Value = Inventory> {
    prop::collection::btree_map(
        any::<ObjectId>(),
        prop::collection::btree_set(any::<EventId>(), 1..=4),
        0..=5,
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
    let freshness = FreshnessWindow {
        max_age: 1_000,
        max_future_skew: 50,
    };
    let retention = RetentionPolicy { retain_for: 1_000 };
    Replica::new(
        name,
        trust_domain,
        ConflictStore::new(vec![auth], freshness, retention),
    )
}

fn signed_root_version(
    signing_key: &SigningKey,
    scope: &str,
    object_id: ObjectId,
    event_id: EventId,
    body: Vec<u8>,
    issued_at: LogicalTime,
) -> Envelope {
    let header = VersionHeader {
        object_id,
        resolves: None,
        parents: Vec::new(),
        body,
    };
    sign_envelope(
        signing_key,
        "alice",
        scope,
        &header.encode(),
        event_id,
        issued_at,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_object_digest_matches_inventory_summary_and_depends_on_object_id(
        object_a in any::<ObjectId>(),
        object_b in any::<ObjectId>(),
        versions in prop::collection::btree_set(any::<EventId>(), 0..=6),
    ) {
        let mut map = BTreeMap::new();
        map.insert(object_a, versions.clone());
        let inv = Inventory::from_object_versions(map);

        let expected = object_digest(&object_a, &versions);
        prop_assert_eq!(inv.summary().get(&object_a).copied(), Some(expected));

        if object_a != object_b {
            prop_assert_ne!(expected, object_digest(&object_b, &versions));
        }
    }

    #[test]
    fn prop_inventory_counts_and_divergence_antisymmetry(
        inv_a in arb_inventory(),
        inv_b in arb_inventory(),
    ) {
        prop_assert_eq!(inv_a.object_count(), inv_a.objects().count());
        prop_assert_eq!(inv_a.is_empty(), inv_a.object_count() == 0);
        let expected_versions: usize = inv_a
            .objects()
            .filter_map(|obj| inv_a.versions(obj))
            .map(BTreeSet::len)
            .sum();
        prop_assert_eq!(inv_a.version_count(), expected_versions);

        // Self-divergence is always empty.
        prop_assert!(diverged_objects(&inv_a.summary(), &inv_a.summary()).is_empty());
        prop_assert!(divergence(&inv_a, &inv_a).is_empty());

        // Diverged object IDs are symmetric.
        let sum_a = inv_a.summary();
        let sum_b = inv_b.summary();
        let div_ids_ab = diverged_objects(&sum_a, &sum_b);
        let div_ids_ba = diverged_objects(&sum_b, &sum_a);
        prop_assert_eq!(&div_ids_ab, &div_ids_ba);

        // Detailed divergence is antisymmetric in missing_local / missing_remote.
        let div_ab = divergence(&inv_a, &inv_b);
        let div_ba = divergence(&inv_b, &inv_a);
        prop_assert_eq!(div_ab.len(), div_ba.len());
        prop_assert_eq!(div_ab.len(), div_ids_ab.len());

        for (ab, ba) in div_ab.iter().zip(div_ba.iter()) {
            prop_assert_eq!(ab.object_id, ba.object_id);
            prop_assert_eq!(&ab.missing_local, &ba.missing_remote);
            prop_assert_eq!(&ab.missing_remote, &ba.missing_local);
            prop_assert_eq!(
                ab.missing_count(),
                ab.missing_local.len() + ab.missing_remote.len()
            );
            prop_assert_eq!(
                ab.is_symmetric(),
                !ab.missing_local.is_empty() && !ab.missing_remote.is_empty()
            );
            prop_assert_eq!(ab.is_symmetric(), ba.is_symmetric());
        }
    }

    #[test]
    fn prop_reconcile_converges_and_second_round_is_quiet(
        seed in any::<[u8; 32]>(),
        a_items in prop::collection::vec((any::<ObjectId>(), any::<EventId>(), prop::collection::vec(any::<u8>(), 0..=8)), 1..=4),
        b_items in prop::collection::vec((any::<ObjectId>(), any::<EventId>(), prop::collection::vec(any::<u8>(), 0..=8)), 1..=4),
    ) {
        // Ensure all event_ids are distinct so neither replica rejects on replay/collision.
        let mut seen_events = BTreeSet::new();
        for (_, ev, _) in a_items.iter().chain(b_items.iter()) {
            prop_assume!(seen_events.insert(*ev));
        }

        let signing_key = SigningKey::from_bytes(&seed);
        let mut rep_a = make_replica("replica-a", "domain:1", &signing_key, &["scope:sync"]);
        let mut rep_b = make_replica("replica-b", "domain:1", &signing_key, &["scope:sync"]);

        let now = 500;
        for (obj, ev, body) in &a_items {
            let env = signed_root_version(&signing_key, "scope:sync", *obj, *ev, body.clone(), now);
            prop_assert!(rep_a.produce(&env, now).is_ok());
        }
        for (obj, ev, body) in &b_items {
            let env = signed_root_version(&signing_key, "scope:sync", *obj, *ev, body.clone(), now);
            prop_assert!(rep_b.produce(&env, now).is_ok());
        }

        let config = SyncScopeConfig::new("scope:sync", "domain:1");
        let ex1 = reconcile(&mut rep_a, &mut rep_b, &config, now);
        prop_assert_eq!(ex1.forward.rejected_count(), 0);
        prop_assert_eq!(ex1.backward.rejected_count(), 0);
        prop_assert_eq!(ex1.forward.accepted_count(), a_items.len());
        prop_assert_eq!(ex1.backward.accepted_count(), b_items.len());
        prop_assert_eq!(rep_a.inventory(), rep_b.inventory());
        prop_assert_eq!(rep_a.kept_count(), a_items.len() + b_items.len());
        prop_assert_eq!(rep_b.kept_count(), a_items.len() + b_items.len());

        let ex2 = reconcile(&mut rep_a, &mut rep_b, &config, now);
        prop_assert!(ex2.is_quiet());
        prop_assert_eq!(ex2.total_sent(), 0);
        prop_assert_eq!(ex2.diverged_object_count(), 0);
    }

    #[test]
    fn prop_reconcile_withholds_out_of_scope_and_expired_versions(
        seed in any::<[u8; 32]>(),
        obj_other_scope in any::<ObjectId>(),
        ev_other_scope in any::<EventId>(),
        obj_expired in any::<ObjectId>(),
        ev_expired in any::<EventId>(),
        retention_window in 10u64..100,
    ) {
        prop_assume!(ev_other_scope != ev_expired);
        let signing_key = SigningKey::from_bytes(&seed);
        let mut rep_a = make_replica(
            "replica-a",
            "domain:1",
            &signing_key,
            &["scope:sync", "scope:other"],
        );
        let mut rep_b = make_replica(
            "replica-b",
            "domain:1",
            &signing_key,
            &["scope:sync", "scope:other"],
        );

        let admit_time = 200;
        let env_other = signed_root_version(
            &signing_key,
            "scope:other",
            obj_other_scope,
            ev_other_scope,
            b"other".to_vec(),
            admit_time,
        );
        let env_expired = signed_root_version(
            &signing_key,
            "scope:sync",
            obj_expired,
            ev_expired,
            b"old".to_vec(),
            admit_time,
        );
        prop_assert!(rep_a.produce(&env_other, admit_time).is_ok());
        prop_assert!(rep_a.produce(&env_expired, admit_time).is_ok());

        let config = SyncScopeConfig::new("scope:sync", "domain:1")
            .with_retention(retention_window);
        let later = admit_time + retention_window;
        let ex = reconcile(&mut rep_a, &mut rep_b, &config, later);

        prop_assert!(ex.is_quiet());
        prop_assert_eq!(ex.total_sent(), 0);
        prop_assert_eq!(ex.total_withheld(), 2);
        prop_assert!(rep_b.inventory().is_empty());
        prop_assert!(
            ex.forward
                .offer
                .withheld
                .contains(&(ev_other_scope, Exclusion::OutsideScope))
        );
        prop_assert!(
            ex.forward
                .offer
                .withheld
                .contains(&(ev_expired, Exclusion::ExpiredRetention))
        );
    }

    #[test]
    fn prop_reconcile_skips_versions_previously_refused_by_remote(
        seed in any::<[u8; 32]>(),
        object_id in any::<ObjectId>(),
        event_id in any::<EventId>(),
        body in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        let signing_key = SigningKey::from_bytes(&seed);
        let mut rep_a = make_replica("replica-a", "domain:1", &signing_key, &["scope:sync"]);
        let mut rep_b = make_replica("replica-b", "domain:1", &signing_key, &["scope:sync"]);

        let now = 500;
        let valid_env =
            signed_root_version(&signing_key, "scope:sync", object_id, event_id, body, now);
        prop_assert!(rep_a.produce(&valid_env, now).is_ok());

        // Remote first receives an unsigned envelope with the same event_id and refuses it.
        let unsigned = Envelope {
            signer: "alice".to_owned(),
            verifying_key: signing_key.verifying_key().to_bytes(),
            signature: None,
            scope: "scope:sync".to_owned(),
            event_id,
            issued_at: now,
            payload_digest: payload_digest(&valid_env.payload),
            payload: valid_env.payload,
        };
        prop_assert!(
            rep_b
                .receive(IngressPath::Remote, &unsigned, "untrusted", now)
                .is_err()
        );
        prop_assert_eq!(rep_b.refused_count(), 1);

        let config = SyncScopeConfig::new("scope:sync", "domain:1");
        let ex = reconcile(&mut rep_a, &mut rep_b, &config, now);
        prop_assert!(ex.is_quiet());
        prop_assert_eq!(ex.total_sent(), 0);
        prop_assert_eq!(ex.forward.offer.refused_count(), 1);
        prop_assert_eq!(ex.forward.offer.refused_by_remote, vec![event_id]);
        prop_assert!(rep_b.inventory().is_empty());
    }
}
