//! Property-based audit suite for `id-sync` slice B09 (`b09_anti_entropy`).
//!
//! Covers inventory digest determinism, divergence symmetry, reconciliation
//! idempotence, private-scope isolation, and refusal tracking (Refs #10262).

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../src/federation/slices/b32_ingest_gate.rs"]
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

use b07_conflict_report::{ConflictStore, ObjectId, RetentionPolicy};
use b08_sync_scope::SyncScopeConfig;
use b09_anti_entropy::{
    Inventory, Replica, diverged_objects, divergence, object_digest, reconcile,
};
use b32_ingest_gate::{Envelope, EventId, FreshnessWindow, SignerAuthorization, sign_envelope};
use ed25519_dalek::SigningKey;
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
    [0xA0 | n; 32]
}

fn ev_id(n: u32) -> EventId {
    let mut id = [0_u8; 32];
    id[..4].copy_from_slice(&n.wrapping_mul(0x9E37_79B9).to_be_bytes());
    id[4..8].copy_from_slice(&n.to_be_bytes());
    id[31] = 0x09;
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
    is_private: bool,
    issued_at: u64,
) -> Envelope {
    let (identity, seed) = if signer_idx % 2 == 0 {
        ("alice", 7_u8)
    } else {
        ("bob", 9_u8)
    };
    let scope = if is_private { PRIVATE } else { SHARED };
    let body = format!("payload-{event_num}");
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
    prop::collection::btree_map(0_u8..5, prop::collection::btree_set(1_u32..16, 1..6), 0..5)
        .prop_map(|raw| {
            let mapped: BTreeMap<ObjectId, BTreeSet<EventId>> = raw
                .into_iter()
                .map(|(o, evs)| (obj_id(o), evs.into_iter().map(ev_id).collect()))
                .collect();
            Inventory::from_object_versions(mapped)
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn inventory_digest_and_counts_invariants(inv in arb_inventory()) {
        let summary = inv.summary();
        prop_assert_eq!(summary.len(), inv.object_count());
        prop_assert_eq!(inv.is_empty(), inv.object_count() == 0);

        let mut total_versions = 0_usize;
        for obj in inv.objects() {
            let vers = inv.versions(obj).unwrap();
            total_versions += vers.len();
            prop_assert_eq!(summary.get(obj), Some(&object_digest(obj, vers)));
            for ev in vers {
                prop_assert!(inv.contains(ev));
            }
        }
        prop_assert_eq!(inv.version_count(), total_versions);
    }

    #[test]
    fn divergence_matches_summary_and_is_symmetric(
        a in arb_inventory(),
        b in arb_inventory(),
    ) {
        let div_ab = divergence(&a, &b);
        let div_ba = divergence(&b, &a);
        let sum_ab = diverged_objects(&a.summary(), &b.summary());
        let sum_ba = diverged_objects(&b.summary(), &a.summary());

        prop_assert_eq!(&sum_ab, &sum_ba);

        let ids_ab: Vec<ObjectId> = div_ab.iter().map(|d| d.object_id).collect();
        let ids_ba: Vec<ObjectId> = div_ba.iter().map(|d| d.object_id).collect();
        prop_assert_eq!(&ids_ab, &sum_ab);
        prop_assert_eq!(&ids_ba, &sum_ab);

        for (x, y) in div_ab.iter().zip(div_ba.iter()) {
            prop_assert_eq!(x.object_id, y.object_id);
            prop_assert_eq!(&x.missing_local, &y.missing_remote);
            prop_assert_eq!(&x.missing_remote, &y.missing_local);
            prop_assert_eq!(x.missing_count(), x.missing_local.len() + x.missing_remote.len());
            // Production `is_symmetric` means both sides are missing
            // the *same number* of versions, not merely that both
            // directions are non-empty.
            prop_assert_eq!(x.is_symmetric(), x.missing_local.len() == x.missing_remote.len());
            prop_assert_eq!(x.is_symmetric(), y.is_symmetric());
        }

        // Self-divergence is always empty.
        prop_assert!(divergence(&a, &a).is_empty());
        prop_assert!(diverged_objects(&a.summary(), &a.summary()).is_empty());
    }

    #[test]
    fn reconcile_converges_shared_is_idempotent_and_isolates_private(
        r1_ops in prop::collection::vec((0_u8..3, any::<bool>()), 0..6),
        r2_ops in prop::collection::vec((0_u8..3, any::<bool>()), 0..6),
    ) {
        let mut r1 = make_replica("r1");
        let mut r2 = make_replica("r2");
        let mut expected_shared: BTreeSet<EventId> = BTreeSet::new();
        let mut r1_private: BTreeSet<EventId> = BTreeSet::new();
        let mut r2_private: BTreeSet<EventId> = BTreeSet::new();

        let mut next_ev = 1_u32;
        for (obj_n, is_priv) in r1_ops {
            let env = make_signed_root(0, next_ev, obj_n, is_priv, START);
            let eid = env.event_id;
            r1.produce(&env, START).unwrap();
            if is_priv {
                r1_private.insert(eid);
            } else {
                expected_shared.insert(eid);
            }
            next_ev += 1;
        }
        for (obj_n, is_priv) in r2_ops {
            let env = make_signed_root(1, next_ev, obj_n, is_priv, START);
            let eid = env.event_id;
            r2.produce(&env, START).unwrap();
            if is_priv {
                r2_private.insert(eid);
            } else {
                expected_shared.insert(eid);
            }
            next_ev += 1;
        }

        let cfg = SyncScopeConfig::new(SHARED, DOMAIN);
        let ex1 = reconcile(&mut r1, &mut r2, &cfg, START + 10);
        prop_assert_eq!(
            ex1.total_sent(),
            ex1.forward.offer.send_count() + ex1.backward.offer.send_count()
        );
        prop_assert_eq!(
            ex1.total_withheld(),
            ex1.forward.offer.withheld_count() + ex1.backward.offer.withheld_count()
        );
        prop_assert_eq!(ex1.diverged_object_count(), ex1.divergence.len());

        let inv1 = r1.inventory();
        let inv2 = r2.inventory();
        for ev in &expected_shared {
            prop_assert!(inv1.contains(ev));
            prop_assert!(inv2.contains(ev));
        }
        for ev in &r1_private {
            prop_assert!(inv1.contains(ev));
            prop_assert!(!inv2.contains(ev));
        }
        for ev in &r2_private {
            prop_assert!(inv2.contains(ev));
            prop_assert!(!inv1.contains(ev));
        }

        // Second round of reconciliation sends nothing more.
        let ex2 = reconcile(&mut r1, &mut r2, &cfg, START + 20);
        prop_assert_eq!(ex2.total_sent(), 0);
        prop_assert!(ex2.is_quiet());
    }

    #[test]
    fn replica_refused_events_skipped_in_offer(
        event_num in 1_u32..500,
        obj_n in 0_u8..3,
    ) {
        let mut r1 = make_replica("r1");
        let r2 = make_replica("r2");
        let env = make_signed_root(0, event_num, obj_n, false, START);
        let eid = env.event_id;
        r1.produce(&env, START).unwrap();

        let cfg = SyncScopeConfig::new(SHARED, DOMAIN);
        let refused: BTreeSet<EventId> = BTreeSet::from([eid]);
        let offer = r1.offer(&r2.inventory(), &refused, &cfg, START + 5);
        prop_assert_eq!(offer.send_count(), 0);
        prop_assert_eq!(offer.refused_count(), 1);
        prop_assert!(offer.refused_by_remote.contains(&eid));
    }
}
