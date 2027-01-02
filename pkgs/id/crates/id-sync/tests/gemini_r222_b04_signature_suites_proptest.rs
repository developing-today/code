//! Property-based integration tests for `id_sync::federation::slices::b04_signature_suites`
//! signature-suite allowlist, canonical CBOR verification, and fail-closed errors (Refs #10207).

use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    ED25519_PUBLIC_KEY_LEN, ED25519_SIGNATURE_LEN, KNOWN_SUITES, SIGNATURE_DOMAIN_PREFIX,
    SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry, known_suite, signing_preimage,
};
use proptest::prelude::*;

fn build_body_entries(
    suite_id: u64,
    key_id: String,
    scope: String,
    event_id: Vec<u8>,
    object_id: Vec<u8>,
    payload_digest: Vec<u8>,
    payload_len: u64,
    issued_at: u64,
) -> Vec<(Value, Value)> {
    vec![
        (Value::Text("suite".to_owned()), Value::UInt(suite_id)),
        (Value::Text("key_id".to_owned()), Value::Text(key_id)),
        (Value::Text("scope".to_owned()), Value::Text(scope)),
        (Value::Text("event_id".to_owned()), Value::Bytes(event_id)),
        (Value::Text("object_id".to_owned()), Value::Bytes(object_id)),
        (
            Value::Text("payload_digest".to_owned()),
            Value::Bytes(payload_digest),
        ),
        (
            Value::Text("payload_len".to_owned()),
            Value::UInt(payload_len),
        ),
        (Value::Text("issued_at".to_owned()), Value::UInt(issued_at)),
    ]
}

fn sign_envelope(
    signing_key: &SigningKey,
    mut entries: Vec<(Value, Value)>,
) -> Result<Vec<u8>, TestCaseError> {
    let body_bytes = encode_canonical(&Value::Map(entries.clone()))
        .map_err(|err| TestCaseError::fail(format!("canonical body encode failed: {err:?}")))?;
    let preimage = signing_preimage(&body_bytes);
    let sig = signing_key.sign(&preimage);
    entries.push((
        Value::Text("signature".to_owned()),
        Value::Bytes(sig.to_bytes().to_vec()),
    ));
    encode_canonical(&Value::Map(entries))
        .map_err(|err| TestCaseError::fail(format!("canonical envelope encode failed: {err:?}")))
}

proptest! {
    #[test]
    fn signing_preimage_is_prefix_zero_body_and_injective(
        body_a in prop::collection::vec(any::<u8>(), 0..96),
        body_b in prop::collection::vec(any::<u8>(), 0..96),
    ) {
        let pre_a = signing_preimage(&body_a);
        prop_assert_eq!(pre_a.len(), SIGNATURE_DOMAIN_PREFIX.len() + 1 + body_a.len());
        prop_assert!(pre_a.starts_with(SIGNATURE_DOMAIN_PREFIX));
        prop_assert_eq!(pre_a[SIGNATURE_DOMAIN_PREFIX.len()], 0_u8);
        prop_assert_eq!(&pre_a[SIGNATURE_DOMAIN_PREFIX.len() + 1..], body_a.as_slice());

        let pre_b = signing_preimage(&body_b);
        prop_assert_eq!(body_a == body_b, pre_a == pre_b);
    }

    #[test]
    fn known_suite_and_registry_allowlist_invariants(id in any::<u16>()) {
        prop_assert_eq!(ED25519_PUBLIC_KEY_LEN, 32);
        prop_assert_eq!(ED25519_SIGNATURE_LEN, 64);
        prop_assert!(!KNOWN_SUITES.is_empty());

        let v1 = SuiteRegistry::v1();
        prop_assert_eq!(v1.len(), 1);
        prop_assert!(!v1.is_empty());
        prop_assert_eq!(v1.allowed(), &[SUITE_ED25519_DET_CBOR_V1]);
        prop_assert_eq!(v1.allows(id), id == SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(known_suite(id).is_some(), id == SUITE_ED25519_DET_CBOR_V1);

        let empty = SuiteRegistry::with_allowlist(&[]);
        prop_assert!(empty.is_empty());
        prop_assert_eq!(empty.len(), 0);
        prop_assert!(!empty.allows(id));
    }

    #[test]
    fn signed_canonical_envelope_verifies_and_preserves_fields(
        key_seed in any::<[u8; 32]>(),
        key_id in "[a-zA-Z0-9._-]{1,24}",
        scope in "[a-z0-9:/_-]{1,24}",
        event_id in prop::collection::vec(any::<u8>(), 1..32),
        object_id in prop::collection::vec(any::<u8>(), 1..32),
        payload_digest in prop::collection::vec(any::<u8>(), 1..32),
        payload_len in any::<u64>(),
        issued_at in any::<u64>(),
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let pk = signing_key.verifying_key().to_bytes();
        let entries = build_body_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            key_id.clone(),
            scope.clone(),
            event_id.clone(),
            object_id.clone(),
            payload_digest.clone(),
            payload_len,
            issued_at,
        );
        let wire = sign_envelope(&signing_key, entries)?;
        let verified = SuiteRegistry::v1()
            .verify(&wire, &pk)
            .map_err(|err| TestCaseError::fail(format!("expected valid verification: {err}")))?;

        prop_assert_eq!(verified.suite, SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(verified.key_id, key_id);
        prop_assert_eq!(verified.scope, scope);
        prop_assert_eq!(verified.event_id, event_id);
        prop_assert_eq!(verified.object_id, object_id);
        prop_assert_eq!(verified.payload_digest, payload_digest);
        prop_assert_eq!(verified.payload_len, payload_len);
        prop_assert_eq!(verified.issued_at, issued_at);
        prop_assert!(verified.signer_id.is_none());
        prop_assert!(verified.sequence.is_none());
        prop_assert!(verified.parent_ids.is_empty());
    }

    #[test]
    fn retired_suite_and_wrong_key_fail_closed(
        key_seed_a in any::<[u8; 32]>(),
        key_seed_b in any::<[u8; 32]>(),
        key_id in "[a-z0-9_-]{1,16}",
        scope in "[a-z0-9/_-]{1,16}",
        issued_at in any::<u64>(),
    ) {
        let sk_a = SigningKey::from_bytes(&key_seed_a);
        let sk_b = SigningKey::from_bytes(&key_seed_b);
        let pk_a = sk_a.verifying_key().to_bytes();
        let pk_b = sk_b.verifying_key().to_bytes();
        prop_assume!(pk_a != pk_b);

        let entries = build_body_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            key_id,
            scope,
            vec![1, 2, 3, 4],
            vec![5, 6, 7, 8],
            vec![9; 32],
            42,
            issued_at,
        );
        let wire = sign_envelope(&sk_a, entries)?;

        let retired = SuiteRegistry::with_allowlist(&[]).verify(&wire, &pk_a);
        prop_assert_eq!(
            &retired,
            &Err(SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1))
        );
        if let Err(err) = &retired {
            prop_assert!(err.is_policy_rejection());
            prop_assert_eq!(err.label(), "disallowed_suite");
        }

        let wrong_key = SuiteRegistry::v1().verify(&wire, &pk_b);
        prop_assert_eq!(&wrong_key, &Err(SuiteError::InvalidSignature));
        if let Err(err) = &wrong_key {
            prop_assert!(!err.is_policy_rejection());
            prop_assert_eq!(err.label(), "invalid_signature");
        }
    }

    #[test]
    fn unknown_suite_and_bad_signature_length_reject_cleanly(
        unknown_suite in 2_u16..=u16::MAX,
        bad_sig in prop::collection::vec(any::<u8>(), 0..96),
        key_seed in any::<[u8; 32]>(),
    ) {
        prop_assume!(bad_sig.len() != ED25519_SIGNATURE_LEN);
        let sk = SigningKey::from_bytes(&key_seed);
        let pk = sk.verifying_key().to_bytes();

        let unknown_entries = build_body_entries(
            u64::from(unknown_suite),
            "k1".to_owned(),
            "sync".to_owned(),
            vec![1],
            vec![2],
            vec![3],
            1,
            1,
        );
        let unknown_wire = sign_envelope(&sk, unknown_entries)?;
        let res_unknown = SuiteRegistry::v1().verify(&unknown_wire, &pk);
        prop_assert_eq!(
            &res_unknown,
            &Err(SuiteError::UnknownSuite(u64::from(unknown_suite)))
        );
        if let Err(err) = &res_unknown {
            prop_assert!(err.is_policy_rejection());
            prop_assert_eq!(err.label(), "unknown_suite");
        }

        let mut bad_len_entries = build_body_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k1".to_owned(),
            "sync".to_owned(),
            vec![1],
            vec![2],
            vec![3],
            1,
            1,
        );
        let bad_len = bad_sig.len();
        bad_len_entries.push((Value::Text("signature".to_owned()), Value::Bytes(bad_sig)));
        let bad_len_wire = encode_canonical(&Value::Map(bad_len_entries))
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err:?}")))?;
        let res_bad_len = SuiteRegistry::v1().verify(&bad_len_wire, &pk);
        prop_assert_eq!(&res_bad_len, &Err(SuiteError::BadSignatureLength(bad_len)));
        if let Err(err) = &res_bad_len {
            prop_assert!(!err.is_policy_rejection());
            prop_assert_eq!(err.label(), "bad_signature_length");
        }
    }
}
