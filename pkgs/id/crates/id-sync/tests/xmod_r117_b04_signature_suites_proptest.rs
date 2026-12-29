//! Property-based tests for `id_sync::federation::slices::b04_signature_suites`.
//!
//! Covers canonical-CBOR Ed25519 envelope verification round-trips,
//! allowlist policy enforcement before cryptographic work, unknown/disallowed
//! suite classification, signature-shape validation, and typed field errors.

use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    ED25519_SIGNATURE_LEN, SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry, known_suite,
    signing_preimage,
};
use proptest::prelude::*;

fn arb_seed() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_text() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_./-]{0,20}"
}

fn arb_bytes() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..=32)
}

fn base_body_entries(
    suite: u64,
    key_id: String,
    event_id: Vec<u8>,
    object_id: Vec<u8>,
    payload_digest: Vec<u8>,
    payload_len: u64,
    issued_at: u64,
    scope: String,
    signer_id: Option<String>,
    sequence: Option<u64>,
    parent_ids: Vec<Vec<u8>>,
) -> Vec<(Value, Value)> {
    let mut entries = vec![
        (Value::Text("suite".to_owned()), Value::UInt(suite)),
        (Value::Text("key_id".to_owned()), Value::Text(key_id)),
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
        (Value::Text("scope".to_owned()), Value::Text(scope)),
    ];
    if let Some(sid) = signer_id {
        entries.push((Value::Text("signer_id".to_owned()), Value::Text(sid)));
    }
    if let Some(seq) = sequence {
        entries.push((Value::Text("sequence".to_owned()), Value::UInt(seq)));
    }
    if !parent_ids.is_empty() {
        entries.push((
            Value::Text("parent_ids".to_owned()),
            Value::Array(parent_ids.into_iter().map(Value::Bytes).collect()),
        ));
    }
    entries
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn valid_v1_envelope_verifies_and_preserves_fields(
        seed in arb_seed(),
        key_id in arb_text(),
        event_id in arb_bytes(),
        object_id in arb_bytes(),
        payload_digest in arb_bytes(),
        payload_len in any::<u64>(),
        issued_at in any::<u64>(),
        scope in arb_text(),
        signer_id in prop::option::of(arb_text()),
        sequence in prop::option::of(any::<u64>()),
        parent_ids in prop::collection::vec(arb_bytes(), 0..=3),
    ) {
        prop_assert!(known_suite(SUITE_ED25519_DET_CBOR_V1).is_some());

        let sk = SigningKey::from_bytes(&seed);
        let pk = sk.verifying_key().to_bytes();

        let body_entries = base_body_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            key_id.clone(),
            event_id.clone(),
            object_id.clone(),
            payload_digest.clone(),
            payload_len,
            issued_at,
            scope.clone(),
            signer_id.clone(),
            sequence,
            parent_ids.clone(),
        );
        let Ok(body_bytes) = encode_canonical(&Value::Map(body_entries.clone())) else {
            prop_assert!(false, "canonical body encode failed");
            return Ok(());
        };
        let sig = sk.sign(&signing_preimage(&body_bytes)).to_bytes();

        let mut env_entries = body_entries;
        env_entries.push((
            Value::Text("signature".to_owned()),
            Value::Bytes(sig.to_vec()),
        ));
        let Ok(env_bytes) = encode_canonical(&Value::Map(env_entries)) else {
            prop_assert!(false, "canonical envelope encode failed");
            return Ok(());
        };

        let v1 = SuiteRegistry::v1();
        prop_assert!(v1.allows(SUITE_ED25519_DET_CBOR_V1));
        let verified = v1.verify(&env_bytes, &pk);
        prop_assert!(verified.is_ok());
        if let Ok(env) = verified {
            prop_assert_eq!(env.suite, SUITE_ED25519_DET_CBOR_V1);
            prop_assert_eq!(env.key_id, key_id);
            prop_assert_eq!(env.signer_id, signer_id);
            prop_assert_eq!(env.event_id, event_id);
            prop_assert_eq!(env.object_id, object_id);
            prop_assert_eq!(env.sequence, sequence);
            prop_assert_eq!(env.parent_ids, parent_ids);
            prop_assert_eq!(env.issued_at, issued_at);
            prop_assert_eq!(env.payload_digest, payload_digest);
            prop_assert_eq!(env.payload_len, payload_len);
            prop_assert_eq!(env.scope, scope);
        }

        // Retired / empty allowlist fails closed with DisallowedSuite
        let empty = SuiteRegistry::with_allowlist(&[]);
        prop_assert!(empty.is_empty());
        let disallowed = empty.verify(&env_bytes, &pk);
        prop_assert_eq!(
            &disallowed,
            &Err(SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1))
        );
        if let Err(e) = disallowed {
            prop_assert!(e.is_policy_rejection());
            prop_assert_eq!(e.label(), "disallowed_suite");
        }
    }

    #[test]
    fn policy_rejection_precedes_crypto_and_handles_unknown_suites(
        seed in arb_seed(),
        bad_suite in 2u64..=100_000,
        short_sig in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        let pk = SigningKey::from_bytes(&seed).verifying_key().to_bytes();

        // Unknown suite fails closed even before signature length check
        let mut entries = base_body_entries(
            bad_suite,
            "k1".to_owned(),
            vec![1],
            vec![2],
            vec![3],
            10,
            100,
            "s".to_owned(),
            None,
            None,
            Vec::new(),
        );
        entries.push((
            Value::Text("signature".to_owned()),
            Value::Bytes(short_sig.clone()),
        ));
        let Ok(env_bytes) = encode_canonical(&Value::Map(entries)) else {
            prop_assert!(false, "encode failed");
            return Ok(());
        };
        let res = SuiteRegistry::v1().verify(&env_bytes, &pk);
        prop_assert_eq!(&res, &Err(SuiteError::UnknownSuite(bad_suite)));
        if let Err(e) = res {
            prop_assert!(e.is_policy_rejection());
            prop_assert_eq!(e.label(), "unknown_suite");
        }

        // Disallowed known suite fails closed before signature length check
        let mut v1_entries = base_body_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k1".to_owned(),
            vec![1],
            vec![2],
            vec![3],
            10,
            100,
            "s".to_owned(),
            None,
            None,
            Vec::new(),
        );
        v1_entries.push((
            Value::Text("signature".to_owned()),
            Value::Bytes(short_sig),
        ));
        let Ok(v1_bytes) = encode_canonical(&Value::Map(v1_entries)) else {
            prop_assert!(false, "encode failed");
            return Ok(());
        };
        let empty = SuiteRegistry::with_allowlist(&[]);
        prop_assert_eq!(
            empty.verify(&v1_bytes, &pk),
            Err(SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1))
        );
    }

    #[test]
    fn signature_shape_tampering_and_missing_field_rejections(
        seed in arb_seed(),
        bad_len in (0usize..=96).prop_filter("not 64", |l| *l != ED25519_SIGNATURE_LEN),
        flip_idx in 0usize..ED25519_SIGNATURE_LEN,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let pk = sk.verifying_key().to_bytes();
        let v1 = SuiteRegistry::v1();

        let body_entries = base_body_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k1".to_owned(),
            vec![1, 2],
            vec![3, 4],
            vec![5, 6],
            42,
            1000,
            "world".to_owned(),
            None,
            None,
            Vec::new(),
        );

        // Missing signature -> MissingSignature
        let Ok(no_sig_bytes) = encode_canonical(&Value::Map(body_entries.clone())) else {
            prop_assert!(false, "encode failed");
            return Ok(());
        };
        prop_assert_eq!(v1.verify(&no_sig_bytes, &pk), Err(SuiteError::MissingSignature));

        // Bad signature length -> BadSignatureLength
        let mut bad_len_entries = body_entries.clone();
        bad_len_entries.push((
            Value::Text("signature".to_owned()),
            Value::Bytes(vec![0xab; bad_len]),
        ));
        let Ok(bad_len_bytes) = encode_canonical(&Value::Map(bad_len_entries)) else {
            prop_assert!(false, "encode failed");
            return Ok(());
        };
        prop_assert_eq!(
            v1.verify(&bad_len_bytes, &pk),
            Err(SuiteError::BadSignatureLength(bad_len))
        );

        // Tampered 64-byte signature -> InvalidSignature
        let Ok(body_bytes) = encode_canonical(&Value::Map(body_entries.clone())) else {
            prop_assert!(false, "encode failed");
            return Ok(());
        };
        let mut sig = sk.sign(&signing_preimage(&body_bytes)).to_bytes();
        sig[flip_idx] ^= 0x01;
        let mut tampered_entries = body_entries.clone();
        tampered_entries.push((
            Value::Text("signature".to_owned()),
            Value::Bytes(sig.to_vec()),
        ));
        let Ok(tampered_bytes) = encode_canonical(&Value::Map(tampered_entries)) else {
            prop_assert!(false, "encode failed");
            return Ok(());
        };
        prop_assert_eq!(
            v1.verify(&tampered_bytes, &pk),
            Err(SuiteError::InvalidSignature)
        );

        // Missing required field "scope" -> MissingField("scope")
        let mut missing_scope: Vec<(Value, Value)> = body_entries
            .iter()
            .filter(|(k, _)| !matches!(k, Value::Text(s) if s == "scope"))
            .cloned()
            .collect();
        missing_scope.push((
            Value::Text("signature".to_owned()),
            Value::Bytes(vec![0u8; ED25519_SIGNATURE_LEN]),
        ));
        let Ok(missing_scope_bytes) = encode_canonical(&Value::Map(missing_scope)) else {
            prop_assert!(false, "encode failed");
            return Ok(());
        };
        prop_assert_eq!(
            v1.verify(&missing_scope_bytes, &pk),
            Err(SuiteError::MissingField("scope"))
        );

        // Wrong type on "issued_at" -> WrongType("issued_at")
        let mut wrong_type: Vec<(Value, Value)> = body_entries
            .into_iter()
            .map(|(k, v)| {
                if matches!(&k, Value::Text(s) if s == "issued_at") {
                    (k, Value::Text("not-a-uint".to_owned()))
                } else {
                    (k, v)
                }
            })
            .collect();
        wrong_type.push((
            Value::Text("signature".to_owned()),
            Value::Bytes(vec![0u8; ED25519_SIGNATURE_LEN]),
        ));
        let Ok(wrong_type_bytes) = encode_canonical(&Value::Map(wrong_type)) else {
            prop_assert!(false, "encode failed");
            return Ok(());
        };
        prop_assert_eq!(
            v1.verify(&wrong_type_bytes, &pk),
            Err(SuiteError::WrongType("issued_at"))
        );
    }
}
