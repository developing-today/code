//! Property-based audit tests for `id_sync::federation::slices::b04_signature_suites`.
//!
//! Covers domain-separated signing preimage injectivity, Ed25519 + canonical-CBOR
//! verification round-trips, tamper/wrong-key rejection, fail-closed suite allowlist
//! policy, and malformed signature/trailing-byte rejection.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    ED25519_SIGNATURE_LEN, SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519_DET_CBOR_V1, SuiteError,
    SuiteRegistry, known_suite, signing_preimage,
};
use proptest::prelude::*;

fn build_body_entries(
    suite: u64,
    key_id: &str,
    scope: &str,
    event_id: &[u8],
    object_id: &[u8],
    payload_digest: &[u8],
    payload_len: u64,
    issued_at: u64,
    signer_id: Option<&str>,
    sequence: Option<u64>,
    parent_ids: &[Vec<u8>],
) -> Vec<(Value, Value)> {
    let mut entries = vec![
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
    ];
    if let Some(sid) = signer_id {
        entries.push((
            Value::Text("signer_id".to_owned()),
            Value::Text(sid.to_owned()),
        ));
    }
    if let Some(seq) = sequence {
        entries.push((Value::Text("sequence".to_owned()), Value::UInt(seq)));
    }
    if !parent_ids.is_empty() {
        let items = parent_ids
            .iter()
            .map(|p| Value::Bytes(p.clone()))
            .collect();
        entries.push((Value::Text("parent_ids".to_owned()), Value::Array(items)));
    }
    entries
}

fn sign_envelope_cbor(key: &SigningKey, mut entries: Vec<(Value, Value)>) -> Vec<u8> {
    let body_bytes = encode_canonical(&Value::Map(entries.clone())).unwrap();
    let preimage = signing_preimage(&body_bytes);
    let sig = key.sign(&preimage);
    entries.push((
        Value::Text("signature".to_owned()),
        Value::Bytes(sig.to_bytes().to_vec()),
    ));
    encode_canonical(&Value::Map(entries)).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn signing_preimage_has_domain_prefix_zero_sep_and_is_injective(
        a in prop::collection::vec(any::<u8>(), 0..128),
        b in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let pa = signing_preimage(&a);
        let pb = signing_preimage(&b);
        prop_assert_eq!(pa.len(), SIGNATURE_DOMAIN_PREFIX.len() + 1 + a.len());
        prop_assert_eq!(&pa[..SIGNATURE_DOMAIN_PREFIX.len()], SIGNATURE_DOMAIN_PREFIX);
        prop_assert_eq!(pa[SIGNATURE_DOMAIN_PREFIX.len()], 0u8);
        prop_assert_eq!(&pa[SIGNATURE_DOMAIN_PREFIX.len() + 1..], a.as_slice());
        prop_assert_eq!(pa == pb, a == b);
    }

    #[test]
    fn v1_signed_envelope_verifies_and_rejects_tampering_or_wrong_key(
        key_seed in prop::array::uniform32(any::<u8>()),
        other_seed in prop::array::uniform32(any::<u8>()),
        key_id in "[a-z0-9_-]{1,16}",
        scope in "[a-z0-9:/_-]{1,24}",
        event_id in prop::collection::vec(any::<u8>(), 1..32),
        object_id in prop::collection::vec(any::<u8>(), 1..32),
        payload_digest in prop::collection::vec(any::<u8>(), 1..32),
        payload_len in any::<u64>(),
        issued_at in any::<u64>(),
        signer_id in prop::option::of("[a-z0-9_-]{1,12}"),
        sequence in prop::option::of(any::<u64>()),
        parent_ids in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..16), 0..3),
        flip_idx in 0usize..ED25519_SIGNATURE_LEN,
    ) {
        prop_assume!(key_seed != other_seed);
        let key = SigningKey::from_bytes(&key_seed);
        let pk = key.verifying_key().to_bytes();
        let other_pk = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();

        let entries = build_body_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            &key_id,
            &scope,
            &event_id,
            &object_id,
            &payload_digest,
            payload_len,
            issued_at,
            signer_id.as_deref(),
            sequence,
            &parent_ids,
        );
        let raw = sign_envelope_cbor(&key, entries.clone());

        let reg = SuiteRegistry::v1();
        prop_assert!(reg.allows(SUITE_ED25519_DET_CBOR_V1));
        prop_assert!(known_suite(SUITE_ED25519_DET_CBOR_V1).is_some());

        let verified = reg.verify(&raw, &pk).unwrap();
        prop_assert_eq!(verified.suite, SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(verified.key_id, key_id);
        prop_assert_eq!(verified.scope, scope);
        prop_assert_eq!(verified.event_id, event_id);
        prop_assert_eq!(verified.object_id, object_id);
        prop_assert_eq!(verified.payload_digest, payload_digest);
        prop_assert_eq!(verified.payload_len, payload_len);
        prop_assert_eq!(verified.issued_at, issued_at);
        prop_assert_eq!(verified.signer_id, signer_id);
        prop_assert_eq!(verified.sequence, sequence);
        prop_assert_eq!(verified.parent_ids, parent_ids);

        // Wrong verifying key fails closed.
        let wrong_key_err = reg.verify(&raw, &other_pk).unwrap_err();
        prop_assert_eq!(wrong_key_err, SuiteError::InvalidSignature);

        // Flipping any signature byte fails closed.
        let body_bytes = encode_canonical(&Value::Map(entries.clone())).unwrap();
        let mut sig_bytes = key.sign(&signing_preimage(&body_bytes)).to_bytes();
        sig_bytes[flip_idx] ^= 0xFF;
        let mut tampered_entries = entries;
        tampered_entries.push((
            Value::Text("signature".to_owned()),
            Value::Bytes(sig_bytes.to_vec()),
        ));
        let tampered_raw = encode_canonical(&Value::Map(tampered_entries)).unwrap();
        let tamper_err = reg.verify(&tampered_raw, &pk).unwrap_err();
        prop_assert_eq!(tamper_err, SuiteError::InvalidSignature);

        // Trailing garbage byte fails canonical CBOR decoding.
        let mut trailing = raw;
        trailing.push(0x00);
        let cbor_err = reg.verify(&trailing, &pk).unwrap_err();
        prop_assert!(matches!(cbor_err, SuiteError::Cbor(_)));
    }

    #[test]
    fn unknown_and_disallowed_suites_fail_closed_before_signature_check(
        key_seed in prop::array::uniform32(any::<u8>()),
        unknown_suite in prop_oneof![Just(0u64), 2u64..=u64::MAX],
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let pk = key.verifying_key().to_bytes();

        let unknown_entries = build_body_entries(
            unknown_suite,
            "k1",
            "scope:a",
            b"ev1",
            b"obj1",
            b"dig1",
            4,
            100,
            None,
            None,
            &[],
        );
        let unknown_raw = sign_envelope_cbor(&key, unknown_entries);
        let err = SuiteRegistry::v1().verify(&unknown_raw, &pk).unwrap_err();
        prop_assert_eq!(err.clone(), SuiteError::UnknownSuite(unknown_suite));
        prop_assert!(err.is_policy_rejection());
        prop_assert_eq!(err.label(), "unknown_suite");

        let v1_entries = build_body_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k1",
            "scope:a",
            b"ev1",
            b"obj1",
            b"dig1",
            4,
            100,
            None,
            None,
            &[],
        );
        let v1_raw = sign_envelope_cbor(&key, v1_entries);
        let empty_reg = SuiteRegistry::with_allowlist(&[]);
        let disallowed = empty_reg.verify(&v1_raw, &pk).unwrap_err();
        prop_assert_eq!(disallowed.clone(), SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1));
        prop_assert!(disallowed.is_policy_rejection());
        prop_assert_eq!(disallowed.label(), "disallowed_suite");
    }

    #[test]
    fn missing_or_wrong_length_signature_is_typed_rejection(
        key_seed in prop::array::uniform32(any::<u8>()),
        bad_len in (0usize..128usize).prop_filter("not 64", |l| *l != ED25519_SIGNATURE_LEN),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let pk = key.verifying_key().to_bytes();
        let base_entries = build_body_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k1",
            "scope:a",
            b"ev1",
            b"obj1",
            b"dig1",
            4,
            100,
            None,
            None,
            &[],
        );

        let missing_raw = encode_canonical(&Value::Map(base_entries.clone())).unwrap();
        prop_assert_eq!(
            SuiteRegistry::v1().verify(&missing_raw, &pk).unwrap_err(),
            SuiteError::MissingSignature
        );

        let mut wrong_type_entries = base_entries.clone();
        wrong_type_entries.push((Value::Text("signature".to_owned()), Value::UInt(42)));
        let wrong_type_raw = encode_canonical(&Value::Map(wrong_type_entries)).unwrap();
        prop_assert_eq!(
            SuiteRegistry::v1().verify(&wrong_type_raw, &pk).unwrap_err(),
            SuiteError::MissingSignature
        );

        let mut bad_len_entries = base_entries;
        bad_len_entries.push((
            Value::Text("signature".to_owned()),
            Value::Bytes(vec![0u8; bad_len]),
        ));
        let bad_len_raw = encode_canonical(&Value::Map(bad_len_entries)).unwrap();
        prop_assert_eq!(
            SuiteRegistry::v1().verify(&bad_len_raw, &pk).unwrap_err(),
            SuiteError::BadSignatureLength(bad_len)
        );
    }
}
