//! Property-based audit suite for `id_sync::federation::slices::b04_signature_suites`
//! (`Refs #4406`, `Refs #25105`).
//!
//! Covers canonical-CBOR Ed25519 envelope verification round-trips, detached
//! signature tampering (`InvalidSignature`), allowlist retirement
//! (`DisallowedSuite`), unknown suite rejection (`UnknownSuite`), signature
//! length bounds (`BadSignatureLength`), missing/mistyped fields, and
//! noncanonical/trailing-byte CBOR rejection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    KNOWN_SUITES, SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry,
    known_suite, signing_preimage,
};
use proptest::prelude::*;

fn build_body_entries(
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
        let arr = parent_ids.iter().cloned().map(Value::Bytes).collect();
        entries.push((Value::Text("parent_ids".to_owned()), Value::Array(arr)));
    }
    entries
}

fn sign_envelope(mut entries: Vec<(Value, Value)>, sk: &SigningKey) -> Vec<u8> {
    let body_bytes = encode_canonical(&Value::Map(entries.clone())).unwrap();
    let preimage = signing_preimage(&body_bytes);
    let sig = sk.sign(&preimage).to_bytes().to_vec();
    entries.push((Value::Text("signature".to_owned()), Value::Bytes(sig)));
    encode_canonical(&Value::Map(entries)).unwrap()
}

proptest! {
    #[test]
    fn valid_v1_envelope_round_trips_and_tamper_or_retirement_fails_closed(
        seed in any::<[u8; 32]>(),
        key_id in "[a-z0-9_-]{1,20}",
        signer_id in prop::option::of("[a-z0-9._-]{1,20}"),
        event_id in prop::collection::vec(any::<u8>(), 1..=32),
        object_id in prop::collection::vec(any::<u8>(), 1..=32),
        sequence in prop::option::of(any::<u64>()),
        parent_ids in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=16), 0..=3),
        issued_at in any::<u64>(),
        payload_digest in prop::collection::vec(any::<u8>(), 32..=32),
        payload_len in any::<u64>(),
        scope in "[a-z0-9._-]{1,20}",
        flip_idx in any::<usize>(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();

        let entries = build_body_entries(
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
        let env_bytes = sign_envelope(entries.clone(), &sk);

        let reg = SuiteRegistry::v1();
        prop_assert!(!reg.is_empty());
        prop_assert_eq!(reg.len(), 1);
        prop_assert!(reg.allows(SUITE_ED25519_DET_CBOR_V1));

        let verified = reg.verify(&env_bytes, &vk).unwrap();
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

        // Retiring suite 1 via empty allowlist fails closed before signature verification.
        let empty_reg = SuiteRegistry::with_allowlist(&[]);
        prop_assert!(empty_reg.is_empty());
        let retired_err = empty_reg.verify(&env_bytes, &vk).unwrap_err();
        prop_assert!(retired_err.is_policy_rejection());
        prop_assert_eq!(retired_err.label(), "disallowed_suite");
        prop_assert_eq!(retired_err, SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1));

        // Tampering with signature rejects with InvalidSignature.
        let body_bytes = encode_canonical(&Value::Map(entries.clone())).unwrap();
        let preimage = signing_preimage(&body_bytes);
        let mut bad_sig = sk.sign(&preimage).to_bytes();
        bad_sig[flip_idx % 64] ^= 0x01;
        let mut bad_entries = entries;
        bad_entries.push((
            Value::Text("signature".to_owned()),
            Value::Bytes(bad_sig.to_vec()),
        ));
        let bad_env = encode_canonical(&Value::Map(bad_entries)).unwrap();
        let sig_err = reg.verify(&bad_env, &vk).unwrap_err();
        prop_assert!(!sig_err.is_policy_rejection());
        prop_assert_eq!(sig_err.label(), "invalid_signature");
        prop_assert_eq!(sig_err, SuiteError::InvalidSignature);

        // Appending trailing bytes rejects at canonical CBOR decode.
        let mut trailing = env_bytes;
        trailing.push(0x00);
        prop_assert!(matches!(reg.verify(&trailing, &vk), Err(SuiteError::Cbor(_))));
    }

    #[test]
    fn unknown_suite_and_bad_signature_length_rejected(
        seed in any::<[u8; 32]>(),
        bad_suite in prop_oneof![Just(0u64), 2u64..=100_000u64],
        bad_sig_len in prop_oneof![0usize..=63usize, 65usize..=96usize],
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let reg = SuiteRegistry::v1();

        let entries_unknown = build_body_entries(
            bad_suite,
            "k1",
            None,
            b"ev",
            b"obj",
            None,
            &[],
            10,
            &[0u8; 32],
            0,
            "scope-a",
        );
        let env_unknown = sign_envelope(entries_unknown, &sk);
        let err = reg.verify(&env_unknown, &vk).unwrap_err();
        prop_assert!(err.is_policy_rejection());
        prop_assert_eq!(err, SuiteError::UnknownSuite(bad_suite));

        let mut entries_len = build_body_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k1",
            None,
            b"ev",
            b"obj",
            None,
            &[],
            10,
            &[0u8; 32],
            0,
            "scope-a",
        );
        entries_len.push((
            Value::Text("signature".to_owned()),
            Value::Bytes(vec![0u8; bad_sig_len]),
        ));
        let env_len = encode_canonical(&Value::Map(entries_len)).unwrap();
        prop_assert_eq!(
            reg.verify(&env_len, &vk),
            Err(SuiteError::BadSignatureLength(bad_sig_len))
        );
    }
}

#[test]
fn known_suites_preimage_and_structural_error_paths() {
    assert_eq!(KNOWN_SUITES.len(), 1);
    assert_eq!(
        known_suite(SUITE_ED25519_DET_CBOR_V1).map(|s| s.name),
        Some("ed25519-det-cbor-v1")
    );
    assert!(known_suite(99).is_none());

    let pre = signing_preimage(b"abc");
    assert!(pre.starts_with(SIGNATURE_DOMAIN_PREFIX));
    assert_eq!(pre[SIGNATURE_DOMAIN_PREFIX.len()], 0u8);
    assert!(pre.ends_with(b"abc"));

    let vk = SigningKey::from_bytes(&[3u8; 32])
        .verifying_key()
        .to_bytes();
    let reg = SuiteRegistry::v1();

    // Missing signature field.
    let no_sig = encode_canonical(&Value::Map(vec![(
        Value::Text("suite".to_owned()),
        Value::UInt(1),
    )]))
    .unwrap();
    assert_eq!(reg.verify(&no_sig, &vk), Err(SuiteError::MissingSignature));

    // Wrong type for suite (text "1" is not uint 1).
    let wrong_suite_type = encode_canonical(&Value::Map(vec![
        (Value::Text("suite".to_owned()), Value::Text("1".to_owned())),
        (
            Value::Text("signature".to_owned()),
            Value::Bytes(vec![0u8; 64]),
        ),
    ]))
    .unwrap();
    assert_eq!(
        reg.verify(&wrong_suite_type, &vk),
        Err(SuiteError::WrongType("suite"))
    );

    // Missing required field (key_id).
    let missing_key_id = encode_canonical(&Value::Map(vec![
        (Value::Text("suite".to_owned()), Value::UInt(1)),
        (
            Value::Text("signature".to_owned()),
            Value::Bytes(vec![0u8; 64]),
        ),
    ]))
    .unwrap();
    assert_eq!(
        reg.verify(&missing_key_id, &vk),
        Err(SuiteError::MissingField("key_id"))
    );
}
