//! Cross-module property-based tests for `federation::slices::b04_signature_suites`,
//! `federation::slices::b05_signer_binding`, and `federation::slices::b08_sync_scope`.
//!
//! Producer batch `20261223-201327` (Rank #2, seed `fb7f7b4a016b1a5c`).
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry, known_suite, signing_preimage,
};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, key_fingerprint, verify_bound_signature,
    verify_signature_presence,
};
use id_sync::federation::slices::b08_sync_scope::{
    Crossing, Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, Withhold, crossing, exclusion,
    plan_exchange, within_capacity,
};
use id_sync::federation::slices::b31_peer_classes::{
    Direction, GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

fn build_signed_cbor_envelope(
    sk: &SigningKey,
    suite: u64,
    key_id: &str,
    scope: &str,
    event_id: &[u8],
    object_id: &[u8],
    payload_digest: &[u8],
    payload_len: u64,
    issued_at: u64,
) -> Vec<u8> {
    let body_entries = vec![
        (
            Value::Text("event_id".to_owned()),
            Value::Bytes(event_id.to_vec()),
        ),
        (Value::Text("issued_at".to_owned()), Value::UInt(issued_at)),
        (
            Value::Text("key_id".to_owned()),
            Value::Text(key_id.to_owned()),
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
        (
            Value::Text("scope".to_owned()),
            Value::Text(scope.to_owned()),
        ),
        (Value::Text("suite".to_owned()), Value::UInt(suite)),
    ];
    let body_val = Value::Map(body_entries.clone());
    let body_bytes = encode_canonical(&body_val).expect("canonical body encodes");
    let preimage = signing_preimage(&body_bytes);
    let sig = sk.sign(&preimage);

    let mut full_entries = body_entries;
    full_entries.push((
        Value::Text("signature".to_owned()),
        Value::Bytes(sig.to_bytes().to_vec()),
    ));
    encode_canonical(&Value::Map(full_entries)).expect("canonical envelope encodes")
}

proptest! {
    #[test]
    fn b04_suite_registry_verify_and_allowlist_fail_closed(
        key_seed in any::<[u8; 32]>(),
        wrong_seed in any::<[u8; 32]>(),
        key_id in "[a-z0-9_-]{1,16}",
        scope in "[a-z0-9_-]{1,16}",
        event_id in prop::collection::vec(any::<u8>(), 4..32),
        object_id in prop::collection::vec(any::<u8>(), 4..32),
        payload_digest in prop::collection::vec(any::<u8>(), 32..=32),
        payload_len in 0u64..100_000,
        issued_at in 1u64..1_000_000,
        unknown_suite in 2u64..100,
    ) {
        prop_assume!(key_seed != wrong_seed);
        let sk = SigningKey::from_bytes(&key_seed);
        let wrong_sk = SigningKey::from_bytes(&wrong_seed);
        let pk = sk.verifying_key().to_bytes();
        let wrong_pk = wrong_sk.verifying_key().to_bytes();

        prop_assert!(known_suite(SUITE_ED25519_DET_CBOR_V1).is_some());
        let reg = SuiteRegistry::v1();
        prop_assert!(reg.allows(SUITE_ED25519_DET_CBOR_V1));

        let bytes = build_signed_cbor_envelope(
            &sk,
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            &key_id,
            &scope,
            &event_id,
            &object_id,
            &payload_digest,
            payload_len,
            issued_at,
        );
        let verified = reg.verify(&bytes, &pk).expect("valid v1 envelope verifies");
        prop_assert_eq!(verified.suite, SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(verified.key_id, key_id.clone());
        prop_assert_eq!(verified.scope, scope.clone());
        prop_assert_eq!(verified.payload_len, payload_len);
        prop_assert_eq!(verified.issued_at, issued_at);

        // Wrong verifying key fails with InvalidSignature.
        prop_assert_eq!(reg.verify(&bytes, &wrong_pk), Err(SuiteError::InvalidSignature));

        // Empty allowlist retires suite 1 and fails closed with DisallowedSuite.
        let retired = SuiteRegistry::with_allowlist(&[]);
        prop_assert_eq!(
            retired.verify(&bytes, &pk),
            Err(SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1))
        );

        // Unknown suite fails closed with UnknownSuite.
        let unknown_bytes = build_signed_cbor_envelope(
            &sk,
            unknown_suite,
            &key_id,
            &scope,
            &event_id,
            &object_id,
            &payload_digest,
            payload_len,
            issued_at,
        );
        prop_assert_eq!(
            reg.verify(&unknown_bytes, &pk),
            Err(SuiteError::UnknownSuite(unknown_suite))
        );
    }

    #[test]
    fn b05_binding_registry_enforces_identity_binding_and_retirement(
        key_seed in any::<[u8; 32]>(),
        id_a in "[a-z0-9]{2,12}",
        id_b in "[a-z0-9]{2,12}",
        msg in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(id_a != id_b);
        let sk = SigningKey::from_bytes(&key_seed);
        let pk = sk.verifying_key().to_bytes();
        let sig = sk.sign(&msg).to_bytes();

        // Presence check succeeds even before binding.
        prop_assert_eq!(verify_signature_presence(&pk, &msg, &sig), Ok(()));

        let mut reg = BindingRegistry::new();
        // Unbound key fails closed with UnboundKey.
        prop_assert!(matches!(
            verify_bound_signature(&reg, &id_a, &pk, &msg, &sig),
            Err(BindingError::UnboundKey { .. })
        ), "expected Err(UnboundKey)");

        // Bind is idempotent for same (identity, key), rejects rebinding to another identity.
        prop_assert_eq!(reg.bind(&id_a, pk), Ok(()));
        prop_assert_eq!(reg.bind(&id_a, pk), Ok(()));
        prop_assert!(reg.is_bound(&id_a, &pk));
        prop_assert!(matches!(
            reg.bind(&id_b, pk),
            Err(BindingError::IdentityMismatch { .. })
        ), "expected Err(IdentityMismatch)");

        // Bound verification succeeds for id_a, fails with IdentityMismatch for id_b.
        let ok = verify_bound_signature(&reg, &id_a, &pk, &msg, &sig).expect("bound sig verifies");
        prop_assert_eq!(ok.identity, id_a.clone());
        prop_assert_eq!(ok.key_fingerprint, key_fingerprint(&pk));
        prop_assert!(matches!(
            verify_bound_signature(&reg, &id_b, &pk, &msg, &sig),
            Err(BindingError::IdentityMismatch { .. })
        ), "expected Err(IdentityMismatch)");

        // Retirement revokes binding cleanly.
        prop_assert_eq!(reg.retire_identity(&id_a), 1);
        prop_assert!(!reg.is_bound(&id_a, &pk));
    }

    #[test]
    fn b08_sync_scope_exclusions_capacity_and_tombstone_crossing(
        scope in "[a-z0-9]{2,10}",
        domain in "[a-z0-9]{2,10}",
        cap in 1usize..6,
        retention in 10u64..100,
        admitted_at in 100u64..500,
    ) {
        let cfg = SyncScopeConfig::new(&scope, &domain)
            .with_capacity(cap)
            .with_retention(retention);

        let now_valid = admitted_at + retention - 1;
        let now_expired = admitted_at + retention;

        let live = ScopedRecord::live("r1", &scope, &domain, "d1", admitted_at);
        let tomb = ScopedRecord::tombstone("r2", &scope, &domain, admitted_at);

        prop_assert_eq!(exclusion(&live, ObjectKind::Content, &cfg, now_valid), None);
        prop_assert_eq!(
            exclusion(&live, ObjectKind::Content, &cfg, now_expired),
            Some(Exclusion::ExpiredRetention)
        );
        prop_assert_eq!(
            exclusion(&tomb, ObjectKind::Content, &cfg, now_valid),
            Some(Exclusion::DeletedByPolicy)
        );
        prop_assert_eq!(exclusion(&tomb, ObjectKind::Tombstone, &cfg, now_valid), None);

        let mut wrong_scope = live.clone();
        wrong_scope.scope = format!("{scope}-other");
        prop_assert_eq!(
            exclusion(&wrong_scope, ObjectKind::Content, &cfg, now_valid),
            Some(Exclusion::OutsideScope)
        );

        let mut wrong_domain = live.clone();
        wrong_domain.trust_domain = format!("{domain}-other");
        prop_assert_eq!(
            exclusion(&wrong_domain, ObjectKind::Content, &cfg, now_valid),
            Some(Exclusion::TenantBoundary)
        );

        // Capacity keeps oldest `cap` live records and holds back the rest.
        let records: Vec<ScopedRecord> = (0..(cap + 3))
            .map(|i| ScopedRecord::live(format!("rec-{i:02}"), &scope, &domain, format!("d{i}"), admitted_at + i as u64))
            .collect();
        let (kept, held_back) = within_capacity(&records, &cfg, now_valid);
        prop_assert_eq!(kept.len(), cap);
        prop_assert_eq!(held_back.len(), 3);
    }

    #[test]
    fn b04_b05_b08_verified_envelope_bridges_into_sync_scope_exchange(
        key_seed in any::<[u8; 32]>(),
        scope in "[a-z0-9]{2,10}",
        domain in "[a-z0-9]{2,10}",
        issued_at in 100u64..500,
    ) {
        let sk = SigningKey::from_bytes(&key_seed);
        let pk = sk.verifying_key().to_bytes();

        let mut bind_reg = BindingRegistry::new();
        bind_reg.bind("peer-1", pk).expect("bind succeeds");

        let env_bytes = build_signed_cbor_envelope(
            &sk,
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k1",
            &scope,
            b"ev-1",
            b"obj-1",
            &[7u8; 32],
            12,
            issued_at,
        );
        let verified = SuiteRegistry::v1()
            .verify(&env_bytes, &pk)
            .expect("b04 suite verify succeeds");
        prop_assert!(bind_reg.is_bound("peer-1", &pk));

        let cfg = SyncScopeConfig::new(&verified.scope, &domain);
        let rec = ScopedRecord::live("obj-1", &verified.scope, &domain, "dig-1", verified.issued_at);

        let mut ops = BTreeSet::new();
        ops.insert(Operation::SendData);
        ops.insert(Operation::AcceptData);
        let policy = PeerPolicy {
            peer_id: "peer-1".to_owned(),
            class: PeerClass::FullyTrusted,
            operations: ops,
            relay_granted: false,
            scope: verified.scope,
            policy_version: 1,
            valid_from: None,
            expires_at: None,
        };

        let c = crossing(
            &rec,
            ObjectKind::Content,
            &cfg,
            Some(&policy),
            Direction::Outbound,
            &GateEvidence::all_pass(),
            issued_at + 1,
        );
        prop_assert_eq!(c, Crossing::Cross);

        let plan = plan_exchange(&cfg, &[rec], &[], Some(&policy), &GateEvidence::all_pass(), issued_at + 1);
        prop_assert!(plan.has_pending_transfer());
        prop_assert!(!plan.converged());

        // Missing policy denies crossing.
        let denied = crossing(
            &ScopedRecord::live("obj-2", &scope, &domain, "dig-2", issued_at),
            ObjectKind::Content,
            &cfg,
            None,
            Direction::Outbound,
            &GateEvidence::all_pass(),
            issued_at + 1,
        );
        prop_assert!(matches!(denied, Crossing::Withhold(Withhold::PeerDenied(_))));
    }
}
