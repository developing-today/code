//! Run 61 property-based audit tests for
//! `id_sync::federation::slices::b04_signature_suites`.
//!
//! Covers suite policy precedence (unknown vs disallowed on fail-closed
//! allowlists), forward-compatible extra canonical CBOR body keys covered by
//! the detached signature, optional field round-trip and wrong-type refusal,
//! non-bytes `signature` handling, `signing_preimage` framing invariants, and
//! `SuiteError::label` / `is_policy_rejection` classification.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    ED25519_SIGNATURE_LEN, KNOWN_SUITES, SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519_DET_CBOR_V1,
    SuiteError, SuiteRegistry, known_suite, signing_preimage,
};
use proptest::prelude::*;

fn t(s: &str) -> Value {
    Value::Text(s.to_owned())
}

fn base_entries(
    suite: u64,
    key_id: &str,
    event_id: &[u8],
    object_id: &[u8],
    issued_at: u64,
    payload_digest: &[u8],
    payload_len: u64,
    scope: &str,
) -> Vec<(Value, Value)> {
    vec![
        (t("suite"), Value::UInt(suite)),
        (t("key_id"), t(key_id)),
        (t("event_id"), Value::Bytes(event_id.to_vec())),
        (t("object_id"), Value::Bytes(object_id.to_vec())),
        (t("issued_at"), Value::UInt(issued_at)),
        (t("payload_digest"), Value::Bytes(payload_digest.to_vec())),
        (t("payload_len"), Value::UInt(payload_len)),
        (t("scope"), t(scope)),
    ]
}

fn sign_entries(sk: &SigningKey, mut body_entries: Vec<(Value, Value)>) -> Vec<u8> {
    let body_bytes = encode_canonical(&Value::Map(body_entries.clone())).expect("encode body");
    let preimage = signing_preimage(&body_bytes);
    let sig = sk.sign(&preimage);
    body_entries.push((t("signature"), Value::Bytes(sig.to_bytes().to_vec())));
    encode_canonical(&Value::Map(body_entries)).expect("encode signed envelope")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_unknown_suite_precedes_empty_allowlist_while_known_suite_is_disallowed(
        sk_seed in any::<[u8; 32]>(),
        unknown_suite in 2u64..=100_000u64,
        issued_at in any::<u64>(),
        payload_len in any::<u64>(),
    ) {
        let sk = SigningKey::from_bytes(&sk_seed);
        let pk = sk.verifying_key().to_bytes();
        let empty = SuiteRegistry::with_allowlist(&[]);
        prop_assert!(empty.is_empty());
        prop_assert_eq!(empty.len(), 0);

        let unknown_env = sign_entries(
            &sk,
            base_entries(unknown_suite, "k1", b"ev", b"obj", issued_at, b"dig", payload_len, "sync"),
        );
        let err_unknown = empty.verify(&unknown_env, &pk).unwrap_err();
        prop_assert!(err_unknown.is_policy_rejection());
        prop_assert_eq!(err_unknown.label(), "unknown_suite");
        prop_assert_eq!(err_unknown, SuiteError::UnknownSuite(unknown_suite));

        let known_env = sign_entries(
            &sk,
            base_entries(
                u64::from(SUITE_ED25519_DET_CBOR_V1),
                "k1",
                b"ev",
                b"obj",
                issued_at,
                b"dig",
                payload_len,
                "sync",
            ),
        );
        let err_disallowed = empty.verify(&known_env, &pk).unwrap_err();
        prop_assert!(err_disallowed.is_policy_rejection());
        prop_assert_eq!(err_disallowed.label(), "disallowed_suite");
        prop_assert_eq!(err_disallowed, SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1));
    }

    #[test]
    fn prop_extra_body_fields_are_signed_and_tamper_evident(
        sk_seed in any::<[u8; 32]>(),
        extra_val in proptest::collection::vec(any::<u8>(), 1..=64),
        flip_idx in any::<usize>(),
        issued_at in any::<u64>(),
        payload_len in any::<u64>(),
    ) {
        let sk = SigningKey::from_bytes(&sk_seed);
        let pk = sk.verifying_key().to_bytes();
        let registry = SuiteRegistry::v1();

        let mut entries = base_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k-ext",
            b"ev-1",
            b"obj-1",
            issued_at,
            b"digest-1",
            payload_len,
            "scope-a",
        );
        entries.push((t("x_future_ext"), Value::Bytes(extra_val.clone())));

        let signed = sign_entries(&sk, entries.clone());
        let verified = registry.verify(&signed, &pk).unwrap();
        prop_assert_eq!(verified.suite, SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(verified.key_id, "k-ext");
        prop_assert_eq!(verified.issued_at, issued_at);
        prop_assert_eq!(verified.payload_len, payload_len);

        // Keep original signature, tamper one byte in x_future_ext, and re-encode.
        let body_bytes = encode_canonical(&Value::Map(entries.clone())).unwrap();
        let sig = sk.sign(&signing_preimage(&body_bytes));
        let mut tampered_val = extra_val;
        let idx = flip_idx % tampered_val.len();
        tampered_val[idx] ^= 0x01;
        let mut tampered_entries = base_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k-ext",
            b"ev-1",
            b"obj-1",
            issued_at,
            b"digest-1",
            payload_len,
            "scope-a",
        );
        tampered_entries.push((t("x_future_ext"), Value::Bytes(tampered_val)));
        tampered_entries.push((t("signature"), Value::Bytes(sig.to_bytes().to_vec())));
        let tampered_wire = encode_canonical(&Value::Map(tampered_entries)).unwrap();

        let err = registry.verify(&tampered_wire, &pk).unwrap_err();
        prop_assert!(!err.is_policy_rejection());
        prop_assert_eq!(err, SuiteError::InvalidSignature);
    }

    #[test]
    fn prop_optional_fields_round_trip_and_reject_wrong_types(
        sk_seed in any::<[u8; 32]>(),
        signer_id in proptest::option::of("[a-z0-9_-]{1,24}"),
        sequence in proptest::option::of(any::<u64>()),
        parent_ids in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..=16), 0..=4),
    ) {
        let sk = SigningKey::from_bytes(&sk_seed);
        let pk = sk.verifying_key().to_bytes();
        let registry = SuiteRegistry::v1();

        let mut entries = base_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k-opt",
            b"ev",
            b"obj",
            42,
            b"dig",
            7,
            "sync",
        );
        if let Some(ref s) = signer_id {
            entries.push((t("signer_id"), t(s)));
        }
        if let Some(seq) = sequence {
            entries.push((t("sequence"), Value::UInt(seq)));
        }
        if !parent_ids.is_empty() {
            entries.push((
                t("parent_ids"),
                Value::Array(parent_ids.iter().cloned().map(Value::Bytes).collect()),
            ));
        }
        let wire = sign_entries(&sk, entries);
        let verified = registry.verify(&wire, &pk).unwrap();
        prop_assert_eq!(verified.signer_id, signer_id);
        prop_assert_eq!(verified.sequence, sequence);
        prop_assert_eq!(verified.parent_ids, parent_ids);

        // Wrong type on optional parent_ids element rejects before signature check.
        let mut bad_entries = base_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k-opt",
            b"ev",
            b"obj",
            42,
            b"dig",
            7,
            "sync",
        );
        bad_entries.push((t("parent_ids"), Value::Array(vec![Value::UInt(9)])));
        bad_entries.push((t("signature"), Value::Bytes(vec![0u8; ED25519_SIGNATURE_LEN])));
        let bad_wire = encode_canonical(&Value::Map(bad_entries)).unwrap();
        prop_assert_eq!(
            registry.verify(&bad_wire, &pk).unwrap_err(),
            SuiteError::WrongType("parent_ids")
        );
    }

    #[test]
    fn prop_signing_preimage_framing_and_non_bytes_signature_refusal(
        body in proptest::collection::vec(any::<u8>(), 0..=256),
        bad_sig_uint in any::<u64>(),
        sk_seed in any::<[u8; 32]>(),
    ) {
        let pre = signing_preimage(&body);
        prop_assert_eq!(pre.len(), SIGNATURE_DOMAIN_PREFIX.len() + 1 + body.len());
        prop_assert_eq!(&pre[..SIGNATURE_DOMAIN_PREFIX.len()], SIGNATURE_DOMAIN_PREFIX);
        prop_assert_eq!(pre[SIGNATURE_DOMAIN_PREFIX.len()], 0u8);
        prop_assert_eq!(&pre[SIGNATURE_DOMAIN_PREFIX.len() + 1..], body.as_slice());

        let sk = SigningKey::from_bytes(&sk_seed);
        let pk = sk.verifying_key().to_bytes();
        let mut entries = base_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k-sig",
            b"ev",
            b"obj",
            1,
            b"dig",
            0,
            "sync",
        );
        entries.push((t("signature"), Value::UInt(bad_sig_uint)));
        let wire = encode_canonical(&Value::Map(entries)).unwrap();
        prop_assert_eq!(
            SuiteRegistry::v1().verify(&wire, &pk).unwrap_err(),
            SuiteError::MissingSignature
        );
    }
}

#[test]
fn known_suites_and_v1_registry_are_consistent() {
    assert_eq!(KNOWN_SUITES.len(), 1);
    let suite = known_suite(SUITE_ED25519_DET_CBOR_V1).expect("suite 1 known");
    assert_eq!(suite.id, SUITE_ED25519_DET_CBOR_V1);
    assert_eq!(suite.name, "ed25519-det-cbor-v1");
    assert!(known_suite(0).is_none());

    let v1 = SuiteRegistry::v1();
    assert!(v1.allows(SUITE_ED25519_DET_CBOR_V1));
    assert_eq!(v1.allowed(), &[SUITE_ED25519_DET_CBOR_V1]);
}
