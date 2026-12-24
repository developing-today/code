//! Property-based invariants for federation slices B04 (`b04_signature_suites`)
//! and B08 (`b08_sync_scope`) (`#10207`, `#10209`, `#9106`, `#4406`, `#20785`).
//!
//! Slice modules are included by path following the federation registry
//! convention (`9110-02`) used by `tests/federation_b04.rs` and
//! `tests/federation_b08.rs`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b04_signature_suites.rs"]
#[allow(dead_code)]
mod b04_signature_suites;

#[path = "../src/federation/slices/b31_peer_classes.rs"]
#[allow(dead_code)]
mod b31_peer_classes;

#[path = "../src/federation/slices/b08_sync_scope.rs"]
#[allow(dead_code)]
mod b08_sync_scope;

use std::collections::BTreeSet;

use b04_signature_suites::{
    SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry, known_suite, signing_preimage,
};
use b08_sync_scope::{
    Crossing, Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, Withhold, crossing, exclusion,
    plan_exchange, within_capacity,
};
use b31_peer_classes::{Direction, GateEvidence, Operation, PeerClass, PeerPolicy};
use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn build_body(
    suite: u64,
    key_id: &str,
    event_id: &[u8],
    object_id: &[u8],
    payload_digest: &[u8],
    payload_len: u64,
    issued_at: u64,
    scope: &str,
) -> Vec<(Value, Value)> {
    vec![
        (Value::Text("suite".to_owned()), Value::UInt(suite)),
        (
            Value::Text("key_id".to_owned()),
            Value::Text(key_id.to_owned()),
        ),
        (
            Value::Text("event_id".to_owned()),
            Value::Bytes(event_id.to_vec()),
        ),
        (
            Value::Text("object_id".to_owned()),
            Value::Bytes(object_id.to_vec()),
        ),
        (
            Value::Text("payload_digest".to_owned()),
            Value::Bytes(payload_digest.to_vec()),
        ),
        (
            Value::Text("payload_len".to_owned()),
            Value::UInt(payload_len),
        ),
        (Value::Text("issued_at".to_owned()), Value::UInt(issued_at)),
        (
            Value::Text("scope".to_owned()),
            Value::Text(scope.to_owned()),
        ),
    ]
}

fn sign_envelope(entries: Vec<(Value, Value)>, key: &SigningKey) -> Vec<u8> {
    let body_bytes = encode_canonical(&Value::Map(entries.clone())).unwrap();
    let preimage = signing_preimage(&body_bytes);
    let sig = key.sign(&preimage).to_bytes();
    let mut full = entries;
    full.push((
        Value::Text("signature".to_owned()),
        Value::Bytes(sig.to_vec()),
    ));
    encode_canonical(&Value::Map(full)).unwrap()
}

fn internal_policy(scope: &str) -> PeerPolicy {
    PeerPolicy {
        peer_id: "internal-peer".to_owned(),
        class: PeerClass::FullyTrusted,
        operations: BTreeSet::from([Operation::AcceptData, Operation::SendData]),
        relay_granted: false,
        scope: scope.to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    // -----------------------------------------------------------------------
    // B04: Signature suite verification and fail-closed allowlist invariants
    // -----------------------------------------------------------------------

    #[test]
    fn b04_verify_roundtrip_and_fail_closed_invariants(
        seed in 1u8..=100u8,
        other_seed in 101u8..=200u8,
        event_id in any::<[u8; 16]>(),
        object_id in any::<[u8; 16]>(),
        payload_digest in any::<[u8; 32]>(),
        payload_len in any::<u64>(),
        issued_at in any::<u64>(),
        unknown_suite in 2u16..=u16::MAX,
    ) {
        let key = signing_key(seed);
        let wrong_key = signing_key(other_seed);
        let pub_bytes = key.verifying_key().to_bytes();
        let wrong_pub = wrong_key.verifying_key().to_bytes();

        prop_assert!(known_suite(SUITE_ED25519_DET_CBOR_V1).is_some());
        prop_assert!(known_suite(unknown_suite).is_none());

        let entries = build_body(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "key-1",
            &event_id,
            &object_id,
            &payload_digest,
            payload_len,
            issued_at,
            "scope/main",
        );
        let wire = sign_envelope(entries.clone(), &key);

        let reg = SuiteRegistry::v1();
        let verified = reg.verify(&wire, &pub_bytes).unwrap();
        prop_assert_eq!(verified.suite, SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(verified.key_id, "key-1");
        prop_assert_eq!(verified.event_id, event_id.to_vec());
        prop_assert_eq!(verified.object_id, object_id.to_vec());
        prop_assert_eq!(verified.payload_digest, payload_digest.to_vec());
        prop_assert_eq!(verified.payload_len, payload_len);
        prop_assert_eq!(verified.issued_at, issued_at);
        prop_assert_eq!(verified.scope, "scope/main");

        // Wrong verifying key fails with InvalidSignature.
        prop_assert_eq!(
            reg.verify(&wire, &wrong_pub),
            Err(SuiteError::InvalidSignature)
        );

        // Trailing garbage fails canonical CBOR decoding.
        let mut trailing = wire.clone();
        trailing.push(0x00);
        prop_assert!(matches!(
            reg.verify(&trailing, &pub_bytes),
            Err(SuiteError::Cbor(_))
        ));

        // Disallowed suite fails closed before signature check.
        let empty_reg = SuiteRegistry::with_allowlist(&[]);
        prop_assert_eq!(
            empty_reg.verify(&wire, &pub_bytes),
            Err(SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1))
        );

        // Unknown suite fails closed before signature check.
        let unknown_entries = build_body(
            u64::from(unknown_suite),
            "key-1",
            &event_id,
            &object_id,
            &payload_digest,
            payload_len,
            issued_at,
            "scope/main",
        );
        let unknown_wire = sign_envelope(unknown_entries, &key);
        prop_assert_eq!(
            reg.verify(&unknown_wire, &pub_bytes),
            Err(SuiteError::UnknownSuite(u64::from(unknown_suite)))
        );

        // Bad signature length fails with BadSignatureLength before dalek call.
        let mut bad_sig_entries = entries;
        bad_sig_entries.push((
            Value::Text("signature".to_owned()),
            Value::Bytes(vec![0xAB; 32]),
        ));
        let bad_sig_wire = encode_canonical(&Value::Map(bad_sig_entries)).unwrap();
        prop_assert_eq!(
            reg.verify(&bad_sig_wire, &pub_bytes),
            Err(SuiteError::BadSignatureLength(32))
        );
    }

    // -----------------------------------------------------------------------
    // B08: Sync scope exclusion order, capacity, and exchange plan invariants
    // -----------------------------------------------------------------------

    #[test]
    fn b08_exclusion_precedence_and_capacity_invariants(
        now in 1_000u64..100_000u64,
        retention in 10u64..500u64,
        capacity in 0usize..=6usize,
        record_count in 1usize..=10usize,
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "tenant-1")
            .with_capacity(capacity)
            .with_retention(retention);

        // Precedence: OutsideScope beats TenantBoundary and NotAuthorized.
        let mut wrong_all = ScopedRecord::live("r0", "scope-b", "tenant-2", "d0", now);
        wrong_all.authorized = false;
        prop_assert_eq!(
            exclusion(&wrong_all, ObjectKind::Content, &cfg, now),
            Some(Exclusion::OutsideScope)
        );

        // TenantBoundary beats NotAuthorized.
        let mut wrong_tenant = ScopedRecord::live("r1", "scope-a", "tenant-2", "d1", now);
        wrong_tenant.authorized = false;
        prop_assert_eq!(
            exclusion(&wrong_tenant, ObjectKind::Content, &cfg, now),
            Some(Exclusion::TenantBoundary)
        );

        // Tombstone content is DeletedByPolicy, while Tombstone object itself may cross.
        let tomb = ScopedRecord::tombstone("rt", "scope-a", "tenant-1", now);
        prop_assert_eq!(
            exclusion(&tomb, ObjectKind::Content, &cfg, now),
            Some(Exclusion::DeletedByPolicy)
        );
        prop_assert_eq!(exclusion(&tomb, ObjectKind::Tombstone, &cfg, now), None);

        let policy = internal_policy("scope-a");
        let gate = GateEvidence::all_pass();
        prop_assert_eq!(
            crossing(&tomb, ObjectKind::Tombstone, &cfg, Some(&policy), Direction::Outbound, &gate, now),
            Crossing::Cross
        );
        prop_assert_eq!(
            crossing(&tomb, ObjectKind::Content, &cfg, Some(&policy), Direction::Outbound, &gate, now),
            Crossing::Withhold(Withhold::Excluded(Exclusion::DeletedByPolicy))
        );

        // within_capacity keeps at most `capacity` live records, oldest first, ignoring tombstones.
        let mut recs: Vec<ScopedRecord> = (0..record_count)
            .map(|idx| {
                ScopedRecord::live(
                    format!("rec-{idx:02}"),
                    "scope-a",
                    "tenant-1",
                    format!("dig-{idx:02}"),
                    now.saturating_sub(u64::try_from(idx).unwrap()),
                )
            })
            .collect();
        recs.push(tomb);

        let (kept, held) = within_capacity(&recs, &cfg, now);
        let expected_kept = record_count.min(capacity);
        prop_assert_eq!(kept.len(), expected_kept);
        prop_assert_eq!(held.len(), record_count.saturating_sub(capacity));

        // Identical local and remote in-bound records converge with no pending transfer.
        let same_plan = plan_exchange(&cfg, &recs, &recs, Some(&policy), &gate, now);
        prop_assert!(!same_plan.has_pending_transfer());
        prop_assert!(same_plan.converged());
    }
}
