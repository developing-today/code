//! Property-based audit suite for `id-sync` slice B09 (`b09_anti_entropy`).
//!
//! Covers object digest determinism and sensitivity, inventory divergence
//! antisymmetry and reflexivity, bidirectional convergence and idempotence,
//! B08 scope/retention withholding, and permanent refusal suppression
//! (Refs #10262, #9110, #4406).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b07_conflict_report::{ConflictStore, ObjectId, RetentionPolicy};
use id_sync::federation::slices::b08_sync_scope::{Exclusion, SyncScopeConfig};
use id_sync::federation::slices::b09_anti_entropy::{
    Inventory, Replica, diverged_objects, divergence, object_digest, reconcile,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, EventId, FreshnessWindow, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

const START: u64 = 10_000;
const WIDE: FreshnessWindow = FreshnessWindow {
    max_age: 1_000_000,
    max_future_skew: 60,
};
const RETENTION: RetentionPolicy = RetentionPolicy { retain_for: 3_600 };
const SHARED: &str = "sync";
const PRIVATE: &str = "private";
const DOMAIN: &str = "fleet";

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn signers() -> Vec<SignerAuthorization> {
    [("alice", 7_u8), ("bob", 9_u8)]
        .iter()
        .map(|(id, seed)| SignerAuthorization {
            identity: (*id).to_owned(),
            verifying_key: signing_key(*seed).verifying_key().to_bytes(),
            scopes: [SHARED, PRIVATE].iter().map(|s| (*s).to_owned()).collect(),
        })
        .collect()
}

fn make_replica(name: &str) -> Replica {
    Replica::new(name, DOMAIN, ConflictStore::new(signers(), WIDE, RETENTION))
}

const fn obj_id(n: u8) -> ObjectId {
    [0xB0 | (n & 0x0F); 32]
}

fn ev_id(n: u32) -> EventId {
    let mut id = [0_u8; 32];
    id[..4].copy_from_slice(&n.wrapping_mul(0x9E37_79B9).to_be_bytes());
    id[4..8].copy_from_slice(&n.to_be_bytes());
    id[31] = 0xB9;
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
    signer_idx: usize,
    event_num: u32,
    object_num: u8,
    scope: &str,
    issued_at: u64,
) -> Envelope {
    let (identity, seed) = if signer_idx % 2 == 0 {
        ("alice", 7_u8)
    } else {
        ("bob", 9_u8)
    };
    let body = format!("v-{event_num}");
    sign_envelope(
        &signing_key(seed),
        identity,
        scope,
        &b07_root_payload(obj_id(object_num), body.as_bytes()),
        ev_id(event_num),
        issued_at,
    )
}

fn arb_inventory() -> impl Strategy<Value = Inventory> {
    prop::collection::btree_map(0_u8..6, prop::collection::btree_set(1_u32..24, 1..6), 0..6)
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
    fn prop_object_digest_and_inventory_counts_invariants(
        obj_num in 0_u8..15,
        events in prop::collection::btree_set(1_u32..100, 0..10),
        extra_ev in 101_u32..200,
    ) {
        let oid = obj_id(obj_num);
        let alt_oid = obj_id((obj_num + 1) % 15);
        let set: BTreeSet<EventId> = events.into_iter().map(ev_id).collect();

        let d1 = object_digest(&oid, &set);
        prop_assert_eq!(d1, object_digest(&oid, &set));
        if oid != alt_oid {
            prop_assert_ne!(d1, object_digest(&alt_oid, &set));
        }

        let mut extended = set.clone();
        extended.insert(ev_id(extra_ev));
        prop_assert_ne!(d1, object_digest(&oid, &extended));

        let mut map = BTreeMap::new();
        let expected_versions = extended.len();
        map.insert(oid, extended);
        let inv = Inventory::from_object_versions(map);
        prop_assert!(!inv.is_empty());
        prop_assert_eq!(inv.object_count(), 1);
        prop_assert_eq!(inv.version_count(), expected_versions);
        prop_assert!(inv.contains(&ev_id(extra_ev)));
    }

    #[test]
    fn prop_divergence_antisymmetry_and_reflexivity(
        local in arb_inventory(),
        remote in arb_inventory(),
    ) {
        prop_assert!(divergence(&local, &local).is_empty());

        let objs = diverged_objects(&local.summary(), &remote.summary());
        for pair in objs.windows(2) {
            prop_assert!(pair[0] < pair[1], "diverged_objects must be strictly ascending");
        }

        let fwd = divergence(&local, &remote);
        let bwd = divergence(&remote, &local);
        prop_assert_eq!(fwd.len(), bwd.len());
        prop_assert_eq!(fwd.len(), objs.len());

        for (f, b) in fwd.iter().zip(bwd.iter()) {
            prop_assert_eq!(f.object_id, b.object_id);
            prop_assert_eq!(&f.missing_local, &b.missing_remote);
            prop_assert_eq!(&f.missing_remote, &b.missing_local);
            prop_assert_eq!(f.missing_count(), b.missing_count());
            prop_assert_eq!(f.is_symmetric(), b.is_symmetric());
        }
    }

    #[test]
    fn prop_reconcile_converges_and_second_pass_is_quiet(
        a_events in prop::collection::btree_set(1_u32..16, 0..6),
        b_events in prop::collection::btree_set(1_u32..16, 0..6),
    ) {
        let mut r1 = make_replica("node-a");
        let mut r2 = make_replica("node-b");

        for &ev in &a_events {
            let env = make_signed_root(0, ev, (ev % 3) as u8, SHARED, START);
            let _ = r1.produce(&env, START);
        }
        for &ev in &b_events {
            let env = make_signed_root(1, ev, (ev % 3) as u8, SHARED, START);
            let _ = r2.produce(&env, START);
        }

        let config = SyncScopeConfig::new(SHARED, DOMAIN);
        let first = reconcile(&mut r1, &mut r2, &config, START + 10);

        let only_a = a_events.difference(&b_events).count();
        let only_b = b_events.difference(&a_events).count();
        prop_assert_eq!(first.forward.offer.send_count(), only_a);
        prop_assert_eq!(first.backward.offer.send_count(), only_b);
        prop_assert_eq!(first.total_sent(), only_a + only_b);
        prop_assert_eq!(first.total_withheld(), 0);
        prop_assert_eq!(first.forward.accepted_count(), only_a);
        prop_assert_eq!(first.backward.accepted_count(), only_b);
        prop_assert_eq!(first.forward.rejected_count(), 0);
        prop_assert_eq!(first.backward.rejected_count(), 0);

        prop_assert!(divergence(&r1.inventory(), &r2.inventory()).is_empty());

        let second = reconcile(&mut r1, &mut r2, &config, START + 20);
        prop_assert!(second.is_quiet());
        prop_assert_eq!(second.total_sent(), 0);
        prop_assert_eq!(second.diverged_object_count(), 0);
    }

    #[test]
    fn prop_reconcile_withholds_outside_scope_and_expired_retention(
        private_events in prop::collection::btree_set(1_u32..10, 1..5),
        old_shared_events in prop::collection::btree_set(20_u32..30, 1..5),
        retention_window in 10_u64..200,
    ) {
        let mut sender = make_replica("sender");
        let mut receiver = make_replica("receiver");

        for &ev in &private_events {
            let env = make_signed_root(0, ev, 0, PRIVATE, START);
            let _ = sender.produce(&env, START);
        }
        for &ev in &old_shared_events {
            let env = make_signed_root(0, ev, 1, SHARED, START);
            let _ = sender.produce(&env, START);
        }

        let config = SyncScopeConfig::new(SHARED, DOMAIN).with_retention(retention_window);
        let now = START + retention_window;
        let ex = reconcile(&mut sender, &mut receiver, &config, now);

        prop_assert!(ex.is_quiet());
        prop_assert_eq!(ex.total_sent(), 0);
        prop_assert_eq!(receiver.kept_count(), 0);
        prop_assert_eq!(
            ex.forward.offer.withheld_count(),
            private_events.len() + old_shared_events.len()
        );

        let mut outside_count = 0usize;
        let mut expired_count = 0usize;
        for (_, reason) in &ex.forward.offer.withheld {
            match reason {
                Exclusion::OutsideScope => outside_count += 1,
                Exclusion::ExpiredRetention => expired_count += 1,
                _ => {}
            }
        }
        prop_assert_eq!(outside_count, private_events.len());
        prop_assert_eq!(expired_count, old_shared_events.len());
    }

    #[test]
    fn prop_refused_versions_are_never_reoffered(
        ev_nums in prop::collection::btree_set(1_u32..20, 1..6),
    ) {
        let mut sender = make_replica("sender");
        for &ev in &ev_nums {
            let env = make_signed_root(0, ev, 0, SHARED, START);
            let _ = sender.produce(&env, START);
        }

        // Receiver only trusts "bob", so it refuses every "alice"-signed version.
        let bob_only = vec![SignerAuthorization {
            identity: "bob".to_owned(),
            verifying_key: signing_key(9).verifying_key().to_bytes(),
            scopes: [SHARED].iter().map(|s| (*s).to_owned()).collect(),
        }];
        let mut receiver = Replica::new(
            "bob-only",
            DOMAIN,
            ConflictStore::new(bob_only, WIDE, RETENTION),
        );

        let config = SyncScopeConfig::new(SHARED, DOMAIN);
        let first = reconcile(&mut sender, &mut receiver, &config, START + 5);
        prop_assert_eq!(first.forward.offer.send_count(), ev_nums.len());
        prop_assert_eq!(first.forward.rejected_count(), ev_nums.len());
        prop_assert_eq!(receiver.refused_count(), ev_nums.len());
        prop_assert_eq!(receiver.kept_count(), 0);

        // Second reconciliation must suppress every refused event without sending.
        let second = reconcile(&mut sender, &mut receiver, &config, START + 10);
        prop_assert!(second.is_quiet());
        prop_assert_eq!(second.total_sent(), 0);
        prop_assert_eq!(second.forward.offer.refused_count(), ev_nums.len());
    }
}
