//! Property-based tests for `federation::slices::b04_signature_suites` and
//! `federation::slices::b05_signer_binding` (Run 33, Rank 1 `113c84523637f230`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry, known_suite, signing_preimage,
};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, key_fingerprint, legacy_preimage_v1,
    verify_bound_signature, verify_signature_presence,
};
use proptest::prelude::*;

fn build_signed_b04_envelope(
    key: &SigningKey,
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
    let sig = key.sign(&preimage).to_bytes().to_vec();

    let mut full_entries = body_entries;
    full_entries.push((Value::Text("signature".to_owned()), Value::Bytes(sig)));
    encode_canonical(&Value::Map(full_entries)).expect("canonical envelope encodes")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn b04_valid_v1_envelope_verifies_and_retired_or_unknown_suite_fails_closed(
        key_seed in any::<[u8; 32]>(),
        event_id in prop::collection::vec(any::<u8>(), 1..32),
        object_id in prop::collection::vec(any::<u8>(), 1..32),
        payload_digest in prop::collection::vec(any::<u8>(), 32..33),
        payload_len in 0u64..100_000u64,
        issued_at in 1u64..2_000_000_000u64,
        unknown_suite in 2u64..65_535u64,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let pk = key.verifying_key().to_bytes();
        let bytes = build_signed_b04_envelope(
            &key,
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k1",
            "world/main",
            &event_id,
            &object_id,
            &payload_digest,
            payload_len,
            issued_at,
        );

        let reg = SuiteRegistry::v1();
        prop_assert!(reg.allows(SUITE_ED25519_DET_CBOR_V1));
        prop_assert!(known_suite(SUITE_ED25519_DET_CBOR_V1).is_some());

        let verified = reg.verify(&bytes, &pk).expect("v1 envelope verifies");
        prop_assert_eq!(verified.suite, SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(verified.key_id, "k1");
        prop_assert_eq!(verified.event_id, event_id);
        prop_assert_eq!(verified.object_id, object_id);
        prop_assert_eq!(verified.payload_len, payload_len);
        prop_assert_eq!(verified.issued_at, issued_at);
        prop_assert_eq!(verified.scope, "world/main");

        // Empty allowlist retires suite 1 and fails closed with DisallowedSuite.
        let empty = SuiteRegistry::with_allowlist(&[]);
        prop_assert_eq!(
            empty.verify(&bytes, &pk),
            Err(SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1))
        );

        // Unknown suite fails closed before any cryptographic work.
        let unknown_bytes = build_signed_b04_envelope(
            &key,
            unknown_suite,
            "k1",
            "world/main",
            &[1, 2],
            &[3, 4],
            &[5; 32],
            0,
            issued_at,
        );
        prop_assert_eq!(
            reg.verify(&unknown_bytes, &pk),
            Err(SuiteError::UnknownSuite(unknown_suite))
        );
    }

    #[test]
    fn b04_bad_signature_length_and_wrong_key_fail_cleanly(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        bad_sig_len in 0usize..63usize,
    ) {
        prop_assume!(key_seed != other_seed);
        let key = SigningKey::from_bytes(&key_seed);
        let other_pk = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();
        let pk = key.verifying_key().to_bytes();
        let reg = SuiteRegistry::v1();

        let valid = build_signed_b04_envelope(
            &key,
            1,
            "k1",
            "scope",
            &[1; 8],
            &[2; 8],
            &[3; 32],
            10,
            1_000,
        );
        prop_assert_eq!(reg.verify(&valid, &other_pk), Err(SuiteError::InvalidSignature));

        let bad_sig_env = encode_canonical(&Value::Map(vec![
            (Value::Text("event_id".to_owned()), Value::Bytes(vec![1; 8])),
            (Value::Text("issued_at".to_owned()), Value::UInt(1_000)),
            (Value::Text("key_id".to_owned()), Value::Text("k1".to_owned())),
            (Value::Text("object_id".to_owned()), Value::Bytes(vec![2; 8])),
            (Value::Text("payload_digest".to_owned()), Value::Bytes(vec![3; 32])),
            (Value::Text("payload_len".to_owned()), Value::UInt(10)),
            (Value::Text("scope".to_owned()), Value::Text("scope".to_owned())),
            (Value::Text("signature".to_owned()), Value::Bytes(vec![0u8; bad_sig_len])),
            (Value::Text("suite".to_owned()), Value::UInt(1)),
        ]))
        .expect("canonical map encodes");
        prop_assert_eq!(
            reg.verify(&bad_sig_env, &pk),
            Err(SuiteError::BadSignatureLength(bad_sig_len))
        );
    }

    #[test]
    fn b05_binding_registry_enforces_identity_before_signature_and_retirement(
        key_seed in any::<[u8; 32]>(),
        msg in prop::collection::vec(any::<u8>(), 1..64),
        id_a in "[a-z]{3,12}",
        id_b in "[a-z]{3,12}",
    ) {
        prop_assume!(id_a != id_b);
        let key = SigningKey::from_bytes(&key_seed);
        let pk = key.verifying_key().to_bytes();
        let sig = key.sign(&msg).to_bytes();

        // Presence check succeeds even without a registry.
        prop_assert!(verify_signature_presence(&pk, &msg, &sig).is_ok());

        let mut reg = BindingRegistry::new();
        // Unbound key fails with UnboundKey even though signature is valid.
        prop_assert_eq!(
            verify_bound_signature(&reg, &id_a, &pk, &msg, &sig),
            Err(BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&pk),
            })
        );

        // Bind to id_a; rebinding same pair is idempotent; binding to id_b is IdentityMismatch.
        prop_assert!(reg.bind(&id_a, pk).is_ok());
        prop_assert!(reg.bind(&id_a, pk).is_ok());
        prop_assert!(reg.is_bound(&id_a, &pk));
        prop_assert!(matches!(
            reg.bind(&id_b, pk),
            Err(BindingError::IdentityMismatch { .. })
        ), "expected Err(IdentityMismatch)");

        let verified = verify_bound_signature(&reg, &id_a, &pk, &msg, &sig)
            .expect("bound signature verifies");
        prop_assert_eq!(verified.identity, id_a.clone());
        prop_assert_eq!(verified.key_fingerprint, key_fingerprint(&pk));

        // Claiming id_b fails with IdentityMismatch even with a valid signature.
        prop_assert!(matches!(
            verify_bound_signature(&reg, &id_b, &pk, &msg, &sig),
            Err(BindingError::IdentityMismatch { .. })
        ), "expected Err(IdentityMismatch)");

        // Retiring id_a removes binding and subsequent verification fails as UnboundKey.
        prop_assert_eq!(reg.retire_identity(&id_a), 1);
        prop_assert_eq!(reg.retire_identity(&id_a), 0);
        prop_assert!(matches!(
            verify_bound_signature(&reg, &id_a, &pk, &msg, &sig),
            Err(BindingError::UnboundKey { .. })
        ), "expected Err(UnboundKey)");

        // Legacy v1 preimage is deterministic JSON.
        let body_val = serde_json::json!({ "k": 1 });
        let legacy = LegacyBodyV1 {
            author: &id_a,
            seq: 1,
            prev: "",
            kind: "note",
            body: &body_val,
            after: &[],
        };
        let p1 = legacy_preimage_v1(&legacy).expect("legacy preimage encodes");
        let p2 = legacy_preimage_v1(&legacy).expect("legacy preimage deterministic");
        prop_assert_eq!(p1, p2);
    }
}
