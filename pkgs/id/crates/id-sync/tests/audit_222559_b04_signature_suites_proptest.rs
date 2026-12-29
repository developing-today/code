//! Property-based tests for `b04_signature_suites` (slice B04, Refs #10207).
//!
//! Covers Ed25519 + deterministic-CBOR round-trips, suite allowlist
//! fail-closed policy enforcement, malformed/tampered signature rejection,
//! missing required field handling, and preimage/CBOR canonicality boundaries.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b04_signature_suites.rs"]
mod b04_signature_suites;

use b04_signature_suites::{
    ED25519_SIGNATURE_LEN, SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519_DET_CBOR_V1, SuiteError,
    SuiteRegistry, known_suite, signing_preimage,
};
use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use proptest::prelude::*;

fn text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

fn bytes(value: &[u8]) -> Value {
    Value::Bytes(value.to_vec())
}

fn build_body(
    suite: u64,
    key_id: &str,
    signer_id: Option<&str>,
    event_id: &[u8],
    object_id: &[u8],
    sequence: Option<u64>,
    parent_ids: &[Vec<u8>],
    issued_at: u64,
    payload_digest: &[u8],
    payload_len: u64,
    scope: &str,
) -> Value {
    let mut entries = vec![
        (text("suite"), Value::UInt(suite)),
        (text("key_id"), text(key_id)),
        (text("event_id"), bytes(event_id)),
        (text("object_id"), bytes(object_id)),
        (text("issued_at"), Value::UInt(issued_at)),
        (text("payload_digest"), bytes(payload_digest)),
        (text("payload_len"), Value::UInt(payload_len)),
        (text("scope"), text(scope)),
    ];
    if let Some(s) = signer_id {
        entries.push((text("signer_id"), text(s)));
    }
    if let Some(seq) = sequence {
        entries.push((text("sequence"), Value::UInt(seq)));
    }
    if !parent_ids.is_empty() {
        entries.push((
            text("parent_ids"),
            Value::Array(parent_ids.iter().map(|p| bytes(p)).collect()),
        ));
    }
    Value::Map(entries)
}

fn sign_body(body: &Value, key: &SigningKey) -> Vec<u8> {
    let body_bytes = encode_canonical(body).expect("canonical body encodes");
    let preimage = signing_preimage(&body_bytes);
    let sig = key.sign(&preimage).to_bytes();
    let Value::Map(mut entries) = body.clone() else {
        panic!("body must be a CBOR map");
    };
    entries.push((text("signature"), Value::Bytes(sig.to_vec())));
    encode_canonical(&Value::Map(entries)).expect("canonical envelope encodes")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_allowed_ed25519_envelope_roundtrip_verifies(
        seed in any::<[u8; 32]>(),
        key_id in "[a-z0-9_-]{1,16}",
        signer_id in proptest::option::of("[a-z0-9:_-]{1,16}"),
        event_id in prop::collection::vec(any::<u8>(), 1..=32),
        object_id in prop::collection::vec(any::<u8>(), 1..=32),
        sequence in proptest::option::of(any::<u64>()),
        parent_ids in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=16), 0..=3),
        issued_at in any::<u64>(),
        payload_digest in prop::collection::vec(any::<u8>(), 1..=32),
        payload_len in any::<u64>(),
        scope in "[a-z0-9/_-]{1,20}",
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let pk = sk.verifying_key().to_bytes();
        let body = build_body(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            &key_id,
            signer_id.as_deref(),
            &event_id,
            &object_id,
            sequence,
            &parent_ids,
            issued_at,
            &payload_digest,
            payload_len,
            &scope,
        );
        let wire = sign_body(&body, &sk);

        let reg = SuiteRegistry::v1();
        prop_assert!(reg.allows(SUITE_ED25519_DET_CBOR_V1));
        prop_assert_eq!(reg.len(), 1);
        prop_assert!(!reg.is_empty());
        prop_assert!(known_suite(SUITE_ED25519_DET_CBOR_V1).is_some());

        let verified = reg.verify(&wire, &pk).expect("valid v1 envelope must verify");
        prop_assert_eq!(verified.suite, SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(verified.key_id, key_id);
        prop_assert_eq!(verified.signer_id, signer_id);
        prop_assert_eq!(verified.event_id, event_id);
        prop_assert_eq!(verified.object_id, object_id);
        prop_assert_eq!(verified.sequence, sequence);
        prop_assert_eq!(verified.parent_ids, parent_ids);
        prop_assert_eq!(verified.issued_at, issued_at);
        prop_assert_eq!(verified.payload_digest, payload_digest);
        prop_assert_eq!(verified.payload_len, payload_len);
        prop_assert_eq!(verified.scope, scope);
    }

    #[test]
    fn prop_unknown_and_overflow_suite_ids_fail_closed(
        seed in any::<[u8; 32]>(),
        suite_id in any::<u64>().prop_filter("must not be known v1 suite", |&id| id != u64::from(SUITE_ED25519_DET_CBOR_V1)),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let pk = sk.verifying_key().to_bytes();
        let body = build_body(
            suite_id,
            "k1",
            None,
            &[1u8; 16],
            &[2u8; 16],
            None,
            &[],
            100,
            &[3u8; 32],
            64,
            "sync",
        );
        let wire = sign_body(&body, &sk);

        let err = SuiteRegistry::v1()
            .verify(&wire, &pk)
            .expect_err("unknown suite must fail closed");
        prop_assert_eq!(err.clone(), SuiteError::UnknownSuite(suite_id));
        prop_assert!(err.is_policy_rejection());
        prop_assert_eq!(err.label(), "unknown_suite");
    }

    #[test]
    fn prop_disallowed_known_suite_fails_closed(
        seed in any::<[u8; 32]>(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let pk = sk.verifying_key().to_bytes();
        let body = build_body(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k1",
            None,
            &[1u8; 16],
            &[2u8; 16],
            Some(1),
            &[],
            100,
            &[3u8; 32],
            64,
            "sync",
        );
        let wire = sign_body(&body, &sk);

        let empty_reg = SuiteRegistry::with_allowlist(&[]);
        prop_assert!(empty_reg.is_empty());
        prop_assert_eq!(empty_reg.len(), 0);
        prop_assert!(!empty_reg.allows(SUITE_ED25519_DET_CBOR_V1));

        let err = empty_reg
            .verify(&wire, &pk)
            .expect_err("retired suite must fail closed");
        prop_assert_eq!(err.clone(), SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1));
        prop_assert!(err.is_policy_rejection());
        prop_assert_eq!(err.label(), "disallowed_suite");
    }

    #[test]
    fn prop_bad_signature_length_and_bitflip_rejected(
        seed in any::<[u8; 32]>(),
        bad_len in (0usize..=128usize).prop_filter("not 64 bytes", |&n| n != ED25519_SIGNATURE_LEN),
        flip_idx in 0usize..ED25519_SIGNATURE_LEN,
        flip_mask in 1u8..=255u8,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let pk = sk.verifying_key().to_bytes();
        let body = build_body(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k1",
            None,
            &[9u8; 16],
            &[8u8; 16],
            None,
            &[],
            42,
            &[7u8; 32],
            12,
            "sync",
        );

        // Wrong signature byte length -> BadSignatureLength
        let Value::Map(mut entries_bad_len) = body.clone() else {
            panic!("body is map");
        };
        entries_bad_len.push((text("signature"), Value::Bytes(vec![0u8; bad_len])));
        let wire_bad_len = encode_canonical(&Value::Map(entries_bad_len)).expect("encodes");
        let err_len = SuiteRegistry::v1()
            .verify(&wire_bad_len, &pk)
            .expect_err("wrong sig len must fail");
        prop_assert_eq!(err_len.clone(), SuiteError::BadSignatureLength(bad_len));
        prop_assert!(!err_len.is_policy_rejection());
        prop_assert_eq!(err_len.label(), "bad_signature_length");

        // Flipped bit in valid signature -> InvalidSignature
        let body_bytes = encode_canonical(&body).expect("encodes");
        let mut sig = sk.sign(&signing_preimage(&body_bytes)).to_bytes();
        sig[flip_idx] ^= flip_mask;
        let Value::Map(mut entries_flip) = body else {
            panic!("body is map");
        };
        entries_flip.push((text("signature"), Value::Bytes(sig.to_vec())));
        let wire_flip = encode_canonical(&Value::Map(entries_flip)).expect("encodes");
        let err_flip = SuiteRegistry::v1()
            .verify(&wire_flip, &pk)
            .expect_err("bit-flipped signature must fail");
        prop_assert_eq!(err_flip.clone(), SuiteError::InvalidSignature);
        prop_assert!(!err_flip.is_policy_rejection());
        prop_assert_eq!(err_flip.label(), "invalid_signature");
    }

    #[test]
    fn prop_missing_required_field_or_trailing_bytes_rejected(
        seed in any::<[u8; 32]>(),
        omit_idx in 0usize..7usize,
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let required_fields = [
            "key_id",
            "event_id",
            "object_id",
            "payload_digest",
            "payload_len",
            "issued_at",
            "scope",
        ];
        let target_field = required_fields[omit_idx];

        let sk = SigningKey::from_bytes(&seed);
        let pk = sk.verifying_key().to_bytes();
        let body = build_body(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k1",
            None,
            &[1u8; 16],
            &[2u8; 16],
            None,
            &[],
            100,
            &[3u8; 32],
            64,
            "sync",
        );

        // Trailing bytes violate canonical CBOR
        let mut wire_with_trailing = sign_body(&body, &sk);
        wire_with_trailing.extend_from_slice(&trailing);
        let err_cbor = SuiteRegistry::v1()
            .verify(&wire_with_trailing, &pk)
            .expect_err("trailing bytes must fail CBOR decode");
        prop_assert!(matches!(err_cbor, SuiteError::Cbor(_)));
        prop_assert_eq!(err_cbor.label(), "cbor");

        // Omitting signature -> MissingSignature
        let unsigned_wire = encode_canonical(&body).expect("encodes");
        let err_no_sig = SuiteRegistry::v1()
            .verify(&unsigned_wire, &pk)
            .expect_err("missing signature must fail");
        prop_assert_eq!(err_no_sig, SuiteError::MissingSignature);

        // Omitting one required field -> MissingField(target_field)
        let Value::Map(entries) = body else {
            panic!("body is map");
        };
        let filtered: Vec<(Value, Value)> = entries
            .into_iter()
            .filter(|(k, _)| !matches!(k, Value::Text(name) if name == target_field))
            .collect();
        let wire_missing = sign_body(&Value::Map(filtered), &sk);
        let err_missing = SuiteRegistry::v1()
            .verify(&wire_missing, &pk)
            .expect_err("missing required field must fail");
        prop_assert_eq!(err_missing, SuiteError::MissingField(target_field));
    }

    #[test]
    fn prop_signing_preimage_has_domain_prefix_and_zero_separator(
        body_bytes in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let preimage = signing_preimage(&body_bytes);
        prop_assert_eq!(
            preimage.len(),
            SIGNATURE_DOMAIN_PREFIX.len() + 1 + body_bytes.len()
        );
        prop_assert_eq!(&preimage[..SIGNATURE_DOMAIN_PREFIX.len()], SIGNATURE_DOMAIN_PREFIX);
        prop_assert_eq!(preimage[SIGNATURE_DOMAIN_PREFIX.len()], 0u8);
        prop_assert_eq!(&preimage[SIGNATURE_DOMAIN_PREFIX.len() + 1..], body_bytes.as_slice());
    }
}
