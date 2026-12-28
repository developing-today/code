#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_sync::federation::slices::b04_signature_suites`.
//!
//! Covers Ed25519 + deterministic-CBOR round-trip verification across arbitrary
//! envelope fields, fail-closed allowlist/unknown-suite policy enforcement before
//! cryptographic verification, signature tampering and wrong-key rejection,
//! typed structural/CBOR error paths, and `signing_preimage` domain separation.
//!
//! Refs #4406, #20785.

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    ED25519_SIGNATURE_LEN, KNOWN_SUITES, SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519_DET_CBOR_V1,
    SuiteError, SuiteRegistry, known_suite, signing_preimage,
};
use proptest::prelude::*;

#[derive(Debug, Clone)]
struct EnvelopeFields {
    key_id: String,
    signer_id: Option<String>,
    event_id: Vec<u8>,
    object_id: Vec<u8>,
    sequence: Option<u64>,
    parent_ids: Vec<Vec<u8>>,
    issued_at: u64,
    payload_digest: Vec<u8>,
    payload_len: u64,
    scope: String,
}

fn canonical_map(mut entries: Vec<(&str, Value)>) -> Value {
    // RFC 8949 deterministic CBOR text-key order: shorter byte length first,
    // then lexicographical byte order.
    entries.sort_by(|(a, _), (b, _)| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
    Value::Map(
        entries
            .into_iter()
            .map(|(k, v)| (Value::Text(k.to_owned()), v))
            .collect(),
    )
}

fn build_body_entries(suite_id: u64, fields: &EnvelopeFields) -> Vec<(&'static str, Value)> {
    let mut entries = vec![
        ("suite", Value::UInt(suite_id)),
        ("key_id", Value::Text(fields.key_id.clone())),
        ("event_id", Value::Bytes(fields.event_id.clone())),
        ("object_id", Value::Bytes(fields.object_id.clone())),
        (
            "payload_digest",
            Value::Bytes(fields.payload_digest.clone()),
        ),
        ("payload_len", Value::UInt(fields.payload_len)),
        ("issued_at", Value::UInt(fields.issued_at)),
        ("scope", Value::Text(fields.scope.clone())),
    ];
    if let Some(ref signer_id) = fields.signer_id {
        entries.push(("signer_id", Value::Text(signer_id.clone())));
    }
    if let Some(seq) = fields.sequence {
        entries.push(("sequence", Value::UInt(seq)));
    }
    if !fields.parent_ids.is_empty() {
        entries.push((
            "parent_ids",
            Value::Array(
                fields
                    .parent_ids
                    .iter()
                    .cloned()
                    .map(Value::Bytes)
                    .collect(),
            ),
        ));
    }
    entries
}

fn sign_envelope(suite_id: u64, fields: &EnvelopeFields, signing_key: &SigningKey) -> Vec<u8> {
    let mut entries = build_body_entries(suite_id, fields);
    let body = canonical_map(entries.clone());
    let body_bytes = encode_canonical(&body).unwrap();
    let preimage = signing_preimage(&body_bytes);
    let signature = signing_key.sign(&preimage);
    entries.push(("signature", Value::Bytes(signature.to_bytes().to_vec())));
    let full = canonical_map(entries);
    encode_canonical(&full).unwrap()
}

fn arb_fields() -> impl Strategy<Value = EnvelopeFields> {
    (
        "[a-z0-9:_-]{1,16}",
        prop::option::of("[a-z0-9:_-]{1,16}"),
        prop::collection::vec(any::<u8>(), 1..=32),
        prop::collection::vec(any::<u8>(), 1..=32),
        prop::option::of(any::<u64>()),
        prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=16), 0..=3),
        prop_oneof![Just(0u64), Just(u64::MAX), any::<u64>()],
        prop::collection::vec(any::<u8>(), 1..=32),
        prop_oneof![Just(0u64), Just(u64::MAX), any::<u64>()],
        "[a-z0-9:/_-]{1,16}",
    )
        .prop_map(
            |(
                key_id,
                signer_id,
                event_id,
                object_id,
                sequence,
                parent_ids,
                issued_at,
                payload_digest,
                payload_len,
                scope,
            )| EnvelopeFields {
                key_id,
                signer_id,
                event_id,
                object_id,
                sequence,
                parent_ids,
                issued_at,
                payload_digest,
                payload_len,
                scope,
            },
        )
}

proptest! {
    #[test]
    fn prop_signed_envelope_roundtrip_verifies_all_fields(
        seed in any::<[u8; 32]>(),
        fields in arb_fields(),
    ) {
        let signing_key = SigningKey::from_bytes(&seed);
        let pubkey = signing_key.verifying_key().to_bytes();
        let envelope = sign_envelope(u64::from(SUITE_ED25519_DET_CBOR_V1), &fields, &signing_key);

        let registry = SuiteRegistry::v1();
        prop_assert_eq!(registry.len(), 1);
        prop_assert!(!registry.is_empty());
        prop_assert!(registry.allows(SUITE_ED25519_DET_CBOR_V1));
        prop_assert_eq!(registry.allowed(), &[SUITE_ED25519_DET_CBOR_V1]);
        prop_assert!(known_suite(SUITE_ED25519_DET_CBOR_V1).is_some());
        prop_assert!(!KNOWN_SUITES.is_empty());

        let verified = registry.verify(&envelope, &pubkey).unwrap();
        prop_assert_eq!(verified.suite, SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(verified.key_id, fields.key_id);
        prop_assert_eq!(verified.signer_id, fields.signer_id);
        prop_assert_eq!(verified.event_id, fields.event_id);
        prop_assert_eq!(verified.object_id, fields.object_id);
        prop_assert_eq!(verified.sequence, fields.sequence);
        prop_assert_eq!(verified.parent_ids, fields.parent_ids);
        prop_assert_eq!(verified.issued_at, fields.issued_at);
        prop_assert_eq!(verified.payload_digest, fields.payload_digest);
        prop_assert_eq!(verified.payload_len, fields.payload_len);
        prop_assert_eq!(verified.scope, fields.scope);
    }

    #[test]
    fn prop_tampered_signature_or_wrong_key_rejected(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        fields in arb_fields(),
        flip_idx in 0usize..ED25519_SIGNATURE_LEN,
        flip_mask in 1u8..=255u8,
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let pub_a = key_a.verifying_key().to_bytes();
        let pub_b = key_b.verifying_key().to_bytes();

        let registry = SuiteRegistry::v1();
        let valid_envelope = sign_envelope(u64::from(SUITE_ED25519_DET_CBOR_V1), &fields, &key_a);

        // Wrong verifying key must fail with InvalidSignature.
        let wrong_key_err = registry.verify(&valid_envelope, &pub_b).unwrap_err();
        prop_assert_eq!(&wrong_key_err, &SuiteError::InvalidSignature);
        prop_assert_eq!(wrong_key_err.label(), "invalid_signature");
        prop_assert!(!wrong_key_err.is_policy_rejection());

        // Flipping any bit in the signature must fail with InvalidSignature.
        let mut entries = build_body_entries(u64::from(SUITE_ED25519_DET_CBOR_V1), &fields);
        let body_bytes = encode_canonical(&canonical_map(entries.clone())).unwrap();
        let mut sig = key_a.sign(&signing_preimage(&body_bytes)).to_bytes();
        sig[flip_idx] ^= flip_mask;
        entries.push(("signature", Value::Bytes(sig.to_vec())));
        let tampered = encode_canonical(&canonical_map(entries)).unwrap();

        let tamper_err = registry.verify(&tampered, &pub_a).unwrap_err();
        prop_assert_eq!(&tamper_err, &SuiteError::InvalidSignature);
    }

    #[test]
    fn prop_suite_policy_rejects_unknown_and_disallowed_before_crypto(
        seed in any::<[u8; 32]>(),
        fields in arb_fields(),
        unknown_suite in prop_oneof![Just(0u64), 2u64..=65_535u64, Just(u64::MAX)],
    ) {
        let signing_key = SigningKey::from_bytes(&seed);
        let pubkey = signing_key.verifying_key().to_bytes();

        // Unknown suite ID fails closed even with an arbitrary dummy signature.
        let mut entries = build_body_entries(unknown_suite, &fields);
        entries.push(("signature", Value::Bytes(vec![0u8; 3])));
        let unknown_bytes = encode_canonical(&canonical_map(entries)).unwrap();
        let err = SuiteRegistry::v1().verify(&unknown_bytes, &pubkey).unwrap_err();
        prop_assert_eq!(&err, &SuiteError::UnknownSuite(unknown_suite));
        prop_assert_eq!(err.label(), "unknown_suite");
        prop_assert!(err.is_policy_rejection());

        // Validly signed v1 envelope fails closed under an empty allowlist.
        let valid_v1 = sign_envelope(u64::from(SUITE_ED25519_DET_CBOR_V1), &fields, &signing_key);
        let empty_reg = SuiteRegistry::with_allowlist(&[]);
        prop_assert!(empty_reg.is_empty());
        prop_assert_eq!(empty_reg.len(), 0);
        prop_assert!(!empty_reg.allows(SUITE_ED25519_DET_CBOR_V1));

        let dis_err = empty_reg.verify(&valid_v1, &pubkey).unwrap_err();
        prop_assert_eq!(&dis_err, &SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1));
        prop_assert_eq!(dis_err.label(), "disallowed_suite");
        prop_assert!(dis_err.is_policy_rejection());
    }

    #[test]
    fn prop_missing_signature_bad_length_and_missing_fields_reject_typed(
        seed in any::<[u8; 32]>(),
        fields in arb_fields(),
        bad_len in prop_oneof![0usize..ED25519_SIGNATURE_LEN, (ED25519_SIGNATURE_LEN + 1)..=96],
        drop_idx in 0usize..7,
    ) {
        let signing_key = SigningKey::from_bytes(&seed);
        let pubkey = signing_key.verifying_key().to_bytes();
        let registry = SuiteRegistry::v1();

        // Missing signature field.
        let no_sig = encode_canonical(&canonical_map(build_body_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            &fields,
        )))
        .unwrap();
        let err = registry.verify(&no_sig, &pubkey).unwrap_err();
        prop_assert_eq!(&err, &SuiteError::MissingSignature);
        prop_assert_eq!(err.label(), "missing_signature");

        // Wrong signature length.
        let mut bad_sig_entries =
            build_body_entries(u64::from(SUITE_ED25519_DET_CBOR_V1), &fields);
        bad_sig_entries.push(("signature", Value::Bytes(vec![0xAA; bad_len])));
        let bad_sig_bytes = encode_canonical(&canonical_map(bad_sig_entries)).unwrap();
        let len_err = registry.verify(&bad_sig_bytes, &pubkey).unwrap_err();
        prop_assert_eq!(&len_err, &SuiteError::BadSignatureLength(bad_len));
        prop_assert_eq!(len_err.label(), "bad_signature_length");

        // Missing one required body field.
        let required_names = [
            "key_id",
            "event_id",
            "object_id",
            "payload_digest",
            "payload_len",
            "issued_at",
            "scope",
        ];
        let dropped = required_names[drop_idx];
        let mut partial: Vec<(&str, Value)> =
            build_body_entries(u64::from(SUITE_ED25519_DET_CBOR_V1), &fields)
                .into_iter()
                .filter(|(k, _)| *k != dropped)
                .collect();
        partial.push(("signature", Value::Bytes(vec![0u8; ED25519_SIGNATURE_LEN])));
        let partial_bytes = encode_canonical(&canonical_map(partial)).unwrap();
        let miss_err = registry.verify(&partial_bytes, &pubkey).unwrap_err();
        prop_assert_eq!(&miss_err, &SuiteError::MissingField(dropped));
        prop_assert_eq!(miss_err.label(), "missing_field");

        // Non-map top-level CBOR value rejects as WrongType("envelope").
        let non_map = encode_canonical(&Value::UInt(42)).unwrap();
        let type_err = registry.verify(&non_map, &pubkey).unwrap_err();
        prop_assert_eq!(&type_err, &SuiteError::WrongType("envelope"));
        prop_assert_eq!(type_err.label(), "wrong_type");
    }

    #[test]
    fn prop_signing_preimage_domain_prefix_and_separator(
        body_bytes in prop::collection::vec(any::<u8>(), 0..=256),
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
