//! Cross-module property-based tests for B06 rejection events, B07 conflict
//! reports, and B09 anti-entropy convergence (#10247, #10248, #10262).
//!
//! Producer batch `20261222-170748` (seed `5432332a3f34985461d190e2aa1383066d44164cc2f682a61201f6ed3d3171d0`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b32_ingest_gate.rs"]
#[allow(dead_code)]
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

#[path = "../src/federation/slices/b06_rejection_events.rs"]
#[allow(dead_code)]
mod b06_rejection_events;

#[path = "../src/federation/slices/b07_conflict_report.rs"]
#[allow(dead_code)]
mod b07_conflict_report;

#[path = "../src/federation/slices/b09_anti_entropy.rs"]
#[allow(dead_code)]
mod b09_anti_entropy;

use std::collections::BTreeSet;

use b06_rejection_events::{ObservedGate, Visibility, verify_chain};
use b07_conflict_report::{
    ConflictStore, ObjectId, RetentionPolicy, VersionHeader,
};
use b08_sync_scope::SyncScopeConfig;
use b09_anti_entropy::{Replica, reconcile};
use b32_ingest_gate::{
    Envelope, EventId, FreshnessWindow, IngressPath, LogicalTime, RejectReason,
    SignerAuthorization, payload_digest,
};
use ed25519_dalek::{Signer, SigningKey};
use proptest::prelude::*;

fn make_signer(seed: u8, identity: &str, scopes: &[&str]) -> (SigningKey, SignerAuthorization) {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let auth = SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
    };
    (key, auth)
}

fn sign_envelope(
    key: &SigningKey,
    signer: &str,
    scope: &str,
    payload: Vec<u8>,
    event_id: EventId,
    issued_at: LogicalTime,
) -> Envelope {
    let mut env = Envelope {
        signer: signer.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        signature: None,
        scope: scope.to_owned(),
        payload_digest: payload_digest(&payload),
        payload,
        event_id,
        issued_at,
    };
    let sig = key.sign(&env.preimage()).to_bytes();
    env.signature = Some(sig);
    env
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn b06_observed_gate_rejection_chain_integrity(
        path_indices in prop::collection::vec(0_usize..5_usize, 1..12),
        now in 1_000_u64..10_000_u64,
    ) {
        let (key, auth) = make_signer(11, "writer-a", &["scope/alpha"]);
        let freshness = FreshnessWindow {
            max_age: 100,
            max_future_skew: 10,
        };
        let mut gate = ObservedGate::new(vec![auth], freshness);

        for (step, &path_idx) in path_indices.iter().enumerate() {
            let path = IngressPath::ALL[path_idx];
            let ev_id = [u8::try_from(step).unwrap_or(255); 32];
            let mut env = sign_envelope(&key, "writer-a", "scope/alpha", b"ok".to_vec(), ev_id, now);
            match step % 4 {
                0 => {
                    // Unsigned rejection
                    env.signature = None;
                    prop_assert_eq!(gate.admit(path, &env, now), Err(RejectReason::Unsigned));
                }
                1 => {
                    // Unauthorized scope
                    let bad_scope = sign_envelope(&key, "writer-a", "scope/other", b"ok".to_vec(), ev_id, now);
                    prop_assert_eq!(
                        gate.admit(path, &bad_scope, now),
                        Err(RejectReason::NotAuthorized { scope: "scope/other".to_owned() })
                    );
                }
                2 => {
                    // Stale envelope
                    let stale = sign_envelope(&key, "writer-a", "scope/alpha", b"ok".to_vec(), ev_id, now - 200);
                    prop_assert_eq!(gate.admit(path, &stale, now), Err(RejectReason::Stale));
                }
                _ => {
                    // Future skew
                    let future = sign_envelope(&key, "writer-a", "scope/alpha", b"ok".to_vec(), ev_id, now + 50);
                    prop_assert_eq!(gate.admit(path, &future, now), Err(RejectReason::FutureSkew));
                }
            }
        }

        let log = gate.log();
        prop_assert_eq!(log.len(), path_indices.len());
        prop_assert!(log.verify_chain().is_ok());
        let total_counted: u64 = log.counts().values().sum();
        prop_assert_eq!(total_counted, log.len() as u64);
        for ev in log.events() {
            prop_assert_eq!(ev.visibility, Visibility::LocalOnly);
        }

        // Tampering any event's sequence breaks chain verification.
        let mut tampered = log.events().to_vec();
        tampered[0].sequence = tampered[0].sequence.wrapping_add(1);
        prop_assert!(verify_chain(&tampered).is_err());
    }

    #[test]
    fn b07_version_header_roundtrip_and_conflict_resolution(
        object_id in any::<ObjectId>(),
        p1 in any::<EventId>(),
        p2 in any::<EventId>(),
        body in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let header = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![p2, p1, p2],
            body: body.clone(),
        };
        let encoded = header.encode();
        let decoded = VersionHeader::decode(&encoded).expect("canonical header decodes");
        let expected_parents: Vec<EventId> = [p1, p2].into_iter().collect::<BTreeSet<_>>().into_iter().collect();
        prop_assert_eq!(decoded.object_id, object_id);
        prop_assert_eq!(decoded.resolves, None);
        prop_assert_eq!(decoded.parents, expected_parents);
        prop_assert_eq!(decoded.body, body);

        // Truncated payload or wrong domain prefix fails closed.
        prop_assert_eq!(VersionHeader::decode(&encoded[..10]), None);
        let mut bad_domain = encoded;
        bad_domain[0] ^= 0xFF;
        prop_assert_eq!(VersionHeader::decode(&bad_domain), None);
    }

    #[test]
    fn b09_reconcile_convergence_and_scope_boundary(
        object_id in any::<ObjectId>(),
        other_object_id in any::<ObjectId>(),
        ev_a_byte in 1_u8..100_u8,
        ev_b_byte in 101_u8..200_u8,
        ev_priv_byte in 201_u8..250_u8,
    ) {
        let (key_a, auth_a) = make_signer(21, "writer-a", &["scope/shared", "scope/private"]);
        let (key_b, auth_b) = make_signer(22, "writer-b", &["scope/shared"]);
        let signers = vec![auth_a, auth_b];
        let freshness = FreshnessWindow {
            max_age: 600,
            max_future_skew: 60,
        };
        let retention = RetentionPolicy { retain_for: 300 };

        let mut replica_a = Replica::new(
            "replica-a",
            "domain-1",
            ConflictStore::new(signers.clone(), freshness, retention),
        );
        let mut replica_b = Replica::new(
            "replica-b",
            "domain-1",
            ConflictStore::new(signers, freshness, retention),
        );

        let now = 2_000_u64;
        let hdr_a = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![],
            body: b"branch-a".to_vec(),
        };
        let hdr_b = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![],
            body: b"branch-b".to_vec(),
        };
        let hdr_priv = VersionHeader {
            object_id: other_object_id,
            resolves: None,
            parents: vec![],
            body: b"private-only".to_vec(),
        };

        let ev_a = [ev_a_byte; 32];
        let ev_b = [ev_b_byte; 32];
        let ev_priv = [ev_priv_byte; 32];

        let env_a = sign_envelope(&key_a, "writer-a", "scope/shared", hdr_a.encode(), ev_a, now);
        let env_b = sign_envelope(&key_b, "writer-b", "scope/shared", hdr_b.encode(), ev_b, now);
        let env_priv = sign_envelope(&key_a, "writer-a", "scope/private", hdr_priv.encode(), ev_priv, now);

        prop_assert!(replica_a.produce(&env_a, now).is_ok());
        prop_assert!(replica_a.produce(&env_priv, now).is_ok());
        prop_assert!(replica_b.produce(&env_b, now).is_ok());

        let config = SyncScopeConfig::new("scope/shared", "domain-1");
        let first = reconcile(&mut replica_a, &mut replica_b, &config, now);
        prop_assert!(!first.is_quiet());

        // Both replicas now hold both shared versions and open a conflict report on `object_id`.
        prop_assert!(replica_a.envelope(&ev_b).is_some());
        prop_assert!(replica_b.envelope(&ev_a).is_some());
        prop_assert_eq!(replica_a.store().heads(&object_id), replica_b.store().heads(&object_id));
        prop_assert_eq!(replica_a.store().heads(&object_id).len(), 2);
        prop_assert!(replica_a.store().open_report(&object_id).is_some());
        prop_assert!(replica_b.store().open_report(&object_id).is_some());

        // Private-scope version never crosses to replica_b.
        prop_assert!(replica_b.envelope(&ev_priv).is_none());

        // Second reconciliation with no new writes is quiet.
        let second = reconcile(&mut replica_a, &mut replica_b, &config, now);
        prop_assert!(second.is_quiet());
    }
}
