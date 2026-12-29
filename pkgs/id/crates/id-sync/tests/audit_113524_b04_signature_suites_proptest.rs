#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `federation::slices::b04_signature_suites` (Run 151).
//!
//! Covers domain-separated `signing_preimage` construction, canonical CBOR
//! envelope sign/verify round-trips, fail-closed suite allowlist policy checks
//! prior to cryptographic verification, detached signature length/validity
//! checks, and typed rejection of missing fields, wrong types, and trailing bytes.

#[allow(dead_code)]
#[path = "../src/federation/slices/b04_signature_suites.rs"]
mod b04;

use b04::{
    ED25519_SIGNATURE_LEN, SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519_DET_CBOR_V1, SuiteError,
    SuiteRegistry, known_suite, signing_preimage,
};
use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use proptest::prelude::*;

fn sort_cbor_entries(entries: &mut [(Value, Value)]) {
    entries.sort_by(|(a, _), (b, _)| {
        encode_canonical(a)
            .unwrap()
            .cmp(&encode_canonical(b).unwrap())
    });
}

fn encode_map(mut entries: Vec<(Value, Value)>) -> Vec<u8> {
    sort_cbor_entries(&mut entries);
    encode_canonical(&Value::Map(entries)).unwrap()
}

#[allow(clippy::too_many_arguments)]
fn build_body_entries(
    suite: Value,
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
) -> Vec<(Value, Value)> {
    let mut entries = vec![
        (Value::Text("suite".to_owned()), suite),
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
        (Value::Text("issued_at".to_owned()), Value::UInt(issued_at)),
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
        entries.push((
            Value::Text("parent_ids".to_owned()),
            Value::Array(parent_ids.iter().cloned().map(Value::Bytes).collect()),
        ));
    }
    entries
}

fn sign_entries(sk: &SigningKey, body_entries: Vec<(Value, Value)>) -> Vec<u8> {
    let body_bytes = encode_map(body_entries.clone());
    let sig = sk.sign(&signing_preimage(&body_bytes));
    let mut full = body_entries;
    full.push((
        Value::Text("signature".to_owned()),
        Value::Bytes(sig.to_bytes().to_vec()),
    ));
    encode_map(full)
}

proptest! {
    #[test]
    fn signing_preimage_has_domain_prefix_zero_sep_and_injectivity(
        a in prop::collection::vec(any::<u8>(), 0..=128),
        b in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let pa = signing_preimage(&a);
        prop_assert_eq!(pa.len(), SIGNATURE_DOMAIN_PREFIX.len() + 1 + a.len());
        prop_assert!(pa.starts_with(SIGNATURE_DOMAIN_PREFIX));
        prop_assert_eq!(pa[SIGNATURE_DOMAIN_PREFIX.len()], 0u8);
        prop_assert_eq!(&pa[SIGNATURE_DOMAIN_PREFIX.len() + 1..], a.as_slice());
        if a != b {
            prop_assert_ne!(pa, signing_preimage(&b));
        }
    }

    #[test]
    fn valid_signed_envelope_verifies_and_roundtrips_all_fields(
        key_seed in any::<[u8; 32]>(),
        key_id in "[a-z0-9._-]{1,20}",
        signer_id in prop::option::of("[a-z0-9._-]{1,20}"),
        event_id in prop::collection::vec(any::<u8>(), 1..=32),
        object_id in prop::collection::vec(any::<u8>(), 1..=32),
        sequence in prop::option::of(any::<u64>()),
        parent_ids in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=16), 0..=3),
        issued_at in any::<u64>(),
        payload_digest in prop::collection::vec(any::<u8>(), 1..=32),
        payload_len in any::<u64>(),
        scope in "[a-z0-9:/_-]{1,24}",
    ) {
        let sk = SigningKey::from_bytes(&key_seed);
        let pk = sk.verifying_key().to_bytes();
        let body = build_body_entries(
            Value::UInt(u64::from(SUITE_ED25519_DET_CBOR_V1)),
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
        let env_bytes = sign_entries(&sk, body);

        let reg = SuiteRegistry::v1();
        prop_assert!(reg.allows(SUITE_ED25519_DET_CBOR_V1));
        prop_assert_eq!(reg.allowed(), &[SUITE_ED25519_DET_CBOR_V1]);
        prop_assert!(known_suite(SUITE_ED25519_DET_CBOR_V1).is_some());

        let verified = reg.verify(&env_bytes, &pk).unwrap();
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
    fn unknown_and_disallowed_suites_fail_closed_before_signature_check(
        key_seed in any::<[u8; 32]>(),
        unknown_id in prop_oneof![Just(0u64), 2u64..=100_000u64],
    ) {
        let sk = SigningKey::from_bytes(&key_seed);
        let pk = sk.verifying_key().to_bytes();

        // Unknown suite fails closed even with garbage signature bytes.
        let mut unknown_entries = build_body_entries(
            Value::UInt(unknown_id),
            "k1",
            None,
            b"ev",
            b"obj",
            None,
            &[],
            10,
            b"dig",
            4,
            "s",
        );
        unknown_entries.push((
            Value::Text("signature".to_owned()),
            Value::Bytes(vec![0u8; 3]),
        ));
        let unknown_bytes = encode_map(unknown_entries);
        let err = SuiteRegistry::v1().verify(&unknown_bytes, &pk).unwrap_err();
        prop_assert_eq!(err.clone(), SuiteError::UnknownSuite(unknown_id));
        prop_assert!(err.is_policy_rejection());

        // Known suite 1 rejected by empty allowlist.
        let valid_body = build_body_entries(
            Value::UInt(u64::from(SUITE_ED25519_DET_CBOR_V1)),
            "k1",
            None,
            b"ev",
            b"obj",
            None,
            &[],
            10,
            b"dig",
            4,
            "s",
        );
        let valid_bytes = sign_entries(&sk, valid_body);
        let empty = SuiteRegistry::with_allowlist(&[]);
        let disallowed = empty.verify(&valid_bytes, &pk).unwrap_err();
        prop_assert_eq!(
            disallowed.clone(),
            SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1)
        );
        prop_assert!(disallowed.is_policy_rejection());
    }

    #[test]
    fn signature_malformation_and_bit_flips_reject_cleanly(
        key_seed in any::<[u8; 32]>(),
        bad_len in prop_oneof![0usize..ED25519_SIGNATURE_LEN, (ED25519_SIGNATURE_LEN + 1)..=80usize],
        flip_idx in 0usize..ED25519_SIGNATURE_LEN,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let sk = SigningKey::from_bytes(&key_seed);
        let pk = sk.verifying_key().to_bytes();
        let reg = SuiteRegistry::v1();

        let base_body = build_body_entries(
            Value::UInt(u64::from(SUITE_ED25519_DET_CBOR_V1)),
            "k1",
            None,
            b"ev",
            b"obj",
            None,
            &[],
            42,
            b"dig",
            9,
            "scope",
        );

        // Missing signature.
        let unsigned = encode_map(base_body.clone());
        prop_assert_eq!(reg.verify(&unsigned, &pk), Err(SuiteError::MissingSignature));

        // Bad signature length.
        let mut wrong_len = base_body.clone();
        wrong_len.push((
            Value::Text("signature".to_owned()),
            Value::Bytes(vec![0xAA; bad_len]),
        ));
        prop_assert_eq!(
            reg.verify(&encode_map(wrong_len), &pk),
            Err(SuiteError::BadSignatureLength(bad_len))
        );

        // Corrupted signature byte.
        let body_bytes = encode_map(base_body.clone());
        let mut sig_bytes = sk.sign(&signing_preimage(&body_bytes)).to_bytes();
        sig_bytes[flip_idx] ^= flip_mask;
        let mut bad_sig = base_body;
        bad_sig.push((
            Value::Text("signature".to_owned()),
            Value::Bytes(sig_bytes.to_vec()),
        ));
        let err = reg.verify(&encode_map(bad_sig), &pk).unwrap_err();
        prop_assert_eq!(err.clone(), SuiteError::InvalidSignature);
        prop_assert!(!err.is_policy_rejection());
    }

    #[test]
    fn missing_required_fields_wrong_types_and_trailing_bytes_reject(
        key_seed in any::<[u8; 32]>(),
        drop_idx in 0usize..7usize,
        trailing_byte in any::<u8>(),
    ) {
        let sk = SigningKey::from_bytes(&key_seed);
        let pk = sk.verifying_key().to_bytes();
        let reg = SuiteRegistry::v1();

        let required_names = [
            "key_id",
            "event_id",
            "object_id",
            "payload_digest",
            "payload_len",
            "issued_at",
            "scope",
        ];
        let drop_name = required_names[drop_idx];

        let mut body = build_body_entries(
            Value::UInt(u64::from(SUITE_ED25519_DET_CBOR_V1)),
            "k1",
            None,
            b"ev",
            b"obj",
            None,
            &[],
            100,
            b"dig",
            5,
            "sc",
        );
        body.retain(|(k, _)| !matches!(k, Value::Text(t) if t == drop_name));
        let missing_env = sign_entries(&sk, body);
        prop_assert_eq!(
            reg.verify(&missing_env, &pk),
            Err(SuiteError::MissingField(drop_name))
        );

        // Wrong type on suite ("1" instead of uint 1).
        let wrong_suite_body = build_body_entries(
            Value::Text("1".to_owned()),
            "k1",
            None,
            b"ev",
            b"obj",
            None,
            &[],
            100,
            b"dig",
            5,
            "sc",
        );
        let wrong_suite_env = sign_entries(&sk, wrong_suite_body);
        prop_assert_eq!(
            reg.verify(&wrong_suite_env, &pk),
            Err(SuiteError::WrongType("suite"))
        );

        // Trailing byte after canonical envelope -> Cbor error.
        let valid_body = build_body_entries(
            Value::UInt(u64::from(SUITE_ED25519_DET_CBOR_V1)),
            "k1",
            None,
            b"ev",
            b"obj",
            None,
            &[],
            100,
            b"dig",
            5,
            "sc",
        );
        let mut with_trailing = sign_entries(&sk, valid_body);
        with_trailing.push(trailing_byte);
        prop_assert!(matches!(
            reg.verify(&with_trailing, &pk),
            Err(SuiteError::Cbor(_))
        ));
    }
}
