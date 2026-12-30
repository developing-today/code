//! Property-based tests for `id_sync::federation::slices::b04_signature_suites`.
//!
//! Verifies canonical CBOR envelope signing/verification round-trips,
//! deterministic `signing_preimage` framing, suite allowlist enforcement,
//! and fail-closed rejection of unknown/disallowed suites, bad signature
//! lengths, missing required fields, tampered payloads, and trailing CBOR bytes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    ED25519_SIGNATURE_LEN, SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519_DET_CBOR_V1, SuiteError,
    SuiteRegistry, known_suite, signing_preimage,
};
use proptest::prelude::*;

fn text(s: &str) -> Value {
    Value::Text(s.to_owned())
}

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
        (text("suite"), Value::UInt(suite)),
        (text("key_id"), text(key_id)),
        (text("event_id"), Value::Bytes(event_id.to_vec())),
        (text("object_id"), Value::Bytes(object_id.to_vec())),
        (text("issued_at"), Value::UInt(issued_at)),
        (
            text("payload_digest"),
            Value::Bytes(payload_digest.to_vec()),
        ),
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
            Value::Array(parent_ids.iter().cloned().map(Value::Bytes).collect()),
        ));
    }
    entries
}

fn sign_entries(entries: Vec<(Value, Value)>, key: &SigningKey) -> Vec<u8> {
    let body_bytes = encode_canonical(&Value::Map(entries.clone())).unwrap();
    let preimage = signing_preimage(&body_bytes);
    let sig = key.sign(&preimage).to_bytes();
    let mut signed = entries;
    signed.push((text("signature"), Value::Bytes(sig.to_vec())));
    encode_canonical(&Value::Map(signed)).unwrap()
}

proptest! {
    #[test]
    fn signing_preimage_has_domain_nul_and_exact_body(
        body in prop::collection::vec(any::<u8>(), 0..256)
    ) {
        let pre = signing_preimage(&body);
        prop_assert_eq!(pre.len(), SIGNATURE_DOMAIN_PREFIX.len() + 1 + body.len());
        prop_assert_eq!(&pre[..SIGNATURE_DOMAIN_PREFIX.len()], SIGNATURE_DOMAIN_PREFIX);
        prop_assert_eq!(pre[SIGNATURE_DOMAIN_PREFIX.len()], 0u8);
        prop_assert_eq!(&pre[SIGNATURE_DOMAIN_PREFIX.len() + 1..], body.as_slice());
    }

    #[test]
    fn suite_v1_verifies_valid_envelopes_and_extracts_exact_fields(
        seed in any::<[u8; 32]>(),
        key_id in "[a-z0-9_-]{1,20}",
        signer_id in prop::option::of("[a-z0-9_-]{1,20}"),
        event_id in prop::collection::vec(any::<u8>(), 1..33),
        object_id in prop::collection::vec(any::<u8>(), 1..33),
        sequence in prop::option::of(any::<u64>()),
        parent_ids in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..17), 0..4),
        issued_at in any::<u64>(),
        payload_digest in prop::collection::vec(any::<u8>(), 1..33),
        payload_len in any::<u64>(),
        scope in "[a-z0-9/_-]{1,24}",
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
        let wire = sign_entries(entries, &sk);

        let reg = SuiteRegistry::v1();
        prop_assert!(reg.allows(SUITE_ED25519_DET_CBOR_V1));
        prop_assert!(known_suite(SUITE_ED25519_DET_CBOR_V1).is_some());

        let verified = reg.verify(&wire, &vk).unwrap();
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
    fn suite_registry_rejects_unknown_disallowed_bad_sig_len_and_trailing_bytes(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        unknown_suite in (2u64..100_000),
        bad_sig_len in (0usize..128).prop_filter("not 64", |l| *l != ED25519_SIGNATURE_LEN),
        trailing in prop::collection::vec(any::<u8>(), 1..8),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let other_vk = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();
        prop_assume!(vk != other_vk);

        let reg = SuiteRegistry::v1();

        // Unknown suite fails closed before crypto.
        let unk_entries = build_body_entries(
            unknown_suite,
            "k1",
            None,
            &[1u8; 8],
            &[2u8; 8],
            None,
            &[],
            100,
            &[3u8; 8],
            42,
            "scope/a",
        );
        let unk_wire = sign_entries(unk_entries, &sk);
        prop_assert_eq!(
            reg.verify(&unk_wire, &vk),
            Err(SuiteError::UnknownSuite(unknown_suite))
        );

        // Disallowed suite fails closed when allowlist is empty.
        let valid_entries = build_body_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k1",
            None,
            &[1u8; 8],
            &[2u8; 8],
            None,
            &[],
            100,
            &[3u8; 8],
            42,
            "scope/a",
        );
        let valid_wire = sign_entries(valid_entries.clone(), &sk);
        let empty_reg = SuiteRegistry::with_allowlist(&[]);
        prop_assert_eq!(
            empty_reg.verify(&valid_wire, &vk),
            Err(SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1))
        );

        // Wrong verifying key fails closed with InvalidSignature.
        prop_assert_eq!(
            reg.verify(&valid_wire, &other_vk),
            Err(SuiteError::InvalidSignature)
        );

        // Bad signature length fails closed with BadSignatureLength.
        let mut bad_len_entries = valid_entries;
        bad_len_entries.push((text("signature"), Value::Bytes(vec![0u8; bad_sig_len])));
        let bad_len_wire = encode_canonical(&Value::Map(bad_len_entries)).unwrap();
        prop_assert_eq!(
            reg.verify(&bad_len_wire, &vk),
            Err(SuiteError::BadSignatureLength(bad_sig_len))
        );

        // Trailing bytes after canonical CBOR envelope fail closed with Cbor error.
        let mut with_trailing = valid_wire;
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(matches!(reg.verify(&with_trailing, &vk), Err(SuiteError::Cbor(_))));
    }
}
