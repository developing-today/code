//! Property-based tests for `b04_signature_suites` canonical CBOR envelopes,
//! suite allowlist fail-closed policy, and signature verification (`Refs #10207`).

use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry, known_suite,
    signing_preimage,
};
use proptest::prelude::*;

fn build_signed_envelope(
    sk: &SigningKey,
    suite_id: u64,
    key_id: &str,
    event_id: &[u8],
    object_id: &[u8],
    payload_digest: &[u8],
    payload_len: u64,
    issued_at: u64,
    scope: &str,
    sig_override: Option<Vec<u8>>,
) -> Result<Vec<u8>, String> {
    let mut entries = vec![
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
        (Value::Text("suite".to_owned()), Value::UInt(suite_id)),
    ];
    let body_bytes =
        encode_canonical(&Value::Map(entries.clone())).map_err(|e| format!("encode body: {e}"))?;
    let sig = match sig_override {
        Some(s) => s,
        None => {
            let preimage = signing_preimage(&body_bytes);
            sk.sign(&preimage).to_bytes().to_vec()
        }
    };
    entries.push((Value::Text("signature".to_owned()), Value::Bytes(sig)));
    encode_canonical(&Value::Map(entries)).map_err(|e| format!("encode env: {e}"))
}

proptest! {
    #[test]
    fn prop_valid_envelope_roundtrip_and_domain_prefix(
        seed in any::<[u8; 32]>(),
        key_id in "[a-z0-9_-]{1,24}",
        scope in "[a-z0-9_/-]{1,24}",
        event_id in prop::collection::vec(any::<u8>(), 1..=32),
        object_id in prop::collection::vec(any::<u8>(), 1..=32),
        payload_digest in prop::collection::vec(any::<u8>(), 32..=32),
        payload_len in any::<u64>(),
        issued_at in any::<u64>(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let pk = sk.verifying_key().to_bytes();

        let preimage = signing_preimage(&event_id);
        prop_assert!(preimage.starts_with(SIGNATURE_DOMAIN_PREFIX));
        prop_assert_eq!(preimage.get(SIGNATURE_DOMAIN_PREFIX.len()), Some(&0u8));
        prop_assert!(known_suite(SUITE_ED25519_DET_CBOR_V1).is_some());

        let Ok(env_bytes) = build_signed_envelope(
            &sk,
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            &key_id,
            &event_id,
            &object_id,
            &payload_digest,
            payload_len,
            issued_at,
            &scope,
            None,
        ) else {
            prop_assert!(false, "canonical encode must succeed");
            unreachable!();
        };

        let registry = SuiteRegistry::v1();
        prop_assert!(!registry.is_empty());
        prop_assert!(registry.allows(SUITE_ED25519_DET_CBOR_V1));

        let Ok(verified) = registry.verify(&env_bytes, &pk) else {
            prop_assert!(false, "valid signed envelope must verify");
            unreachable!();
        };
        prop_assert_eq!(verified.suite, SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(verified.key_id, key_id);
        prop_assert_eq!(verified.event_id, event_id);
        prop_assert_eq!(verified.object_id, object_id);
        prop_assert_eq!(verified.payload_digest, payload_digest);
        prop_assert_eq!(verified.payload_len, payload_len);
        prop_assert_eq!(verified.issued_at, issued_at);
        prop_assert_eq!(verified.scope, scope);
    }

    #[test]
    fn prop_unknown_and_disallowed_suites_fail_closed(
        seed in any::<[u8; 32]>(),
        unknown_suite in 2u64..=100_000u64,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let pk = sk.verifying_key().to_bytes();

        let Ok(unknown_env) = build_signed_envelope(
            &sk,
            unknown_suite,
            "k1",
            b"ev",
            b"obj",
            &[0u8; 32],
            0,
            1,
            "scope",
            None,
        ) else {
            prop_assert!(false, "encode must succeed");
            unreachable!();
        };
        let err = SuiteRegistry::v1().verify(&unknown_env, &pk);
        prop_assert_eq!(err.as_ref(), Err(&SuiteError::UnknownSuite(unknown_suite)));
        if let Err(e) = err {
            prop_assert!(e.is_policy_rejection());
            prop_assert_eq!(e.label(), "unknown_suite");
        }

        let Ok(v1_env) = build_signed_envelope(
            &sk,
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k1",
            b"ev",
            b"obj",
            &[0u8; 32],
            0,
            1,
            "scope",
            None,
        ) else {
            prop_assert!(false, "encode must succeed");
            unreachable!();
        };
        let empty_registry = SuiteRegistry::with_allowlist(&[]);
        prop_assert!(empty_registry.is_empty());
        let disallowed = empty_registry.verify(&v1_env, &pk);
        prop_assert_eq!(
            disallowed.as_ref(),
            Err(&SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1))
        );
        if let Err(e) = disallowed {
            prop_assert!(e.is_policy_rejection());
            prop_assert_eq!(e.label(), "disallowed_suite");
        }
    }

    #[test]
    fn prop_bad_signature_length_and_wrong_key_reject(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        bad_len in prop::collection::vec(any::<u8>(), 0..=63),
    ) {
        let sk_a = SigningKey::from_bytes(&seed_a);
        let pk_a = sk_a.verifying_key().to_bytes();
        let pk_b = SigningKey::from_bytes(&seed_b).verifying_key().to_bytes();
        prop_assume!(pk_a != pk_b);

        let registry = SuiteRegistry::v1();
        let Ok(short_sig_env) = build_signed_envelope(
            &sk_a,
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k1",
            b"ev",
            b"obj",
            &[1u8; 32],
            10,
            42,
            "s",
            Some(bad_len.clone()),
        ) else {
            prop_assert!(false, "encode must succeed");
            unreachable!();
        };
        prop_assert_eq!(
            registry.verify(&short_sig_env, &pk_a),
            Err(SuiteError::BadSignatureLength(bad_len.len()))
        );

        let Ok(valid_env) = build_signed_envelope(
            &sk_a,
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k1",
            b"ev",
            b"obj",
            &[1u8; 32],
            10,
            42,
            "s",
            None,
        ) else {
            prop_assert!(false, "encode must succeed");
            unreachable!();
        };
        prop_assert_eq!(
            registry.verify(&valid_env, &pk_b),
            Err(SuiteError::InvalidSignature)
        );
    }

    #[test]
    fn prop_arbitrary_bytes_fail_closed_with_valid_label(
        raw in prop::collection::vec(any::<u8>(), 0..=128),
        seed in any::<[u8; 32]>(),
    ) {
        let pk = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
        let res = SuiteRegistry::v1().verify(&raw, &pk);
        if let Err(err) = res {
            let label = err.label();
            prop_assert!(!label.is_empty());
            prop_assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        }
    }
}
