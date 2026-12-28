//! Property-based tests for `id_sync::federation::slices::b04_signature_suites`.
//!
//! Covers allowlist policy gating, signing preimage domain separation and
//! injectivity, canonical CBOR envelope round-trips, unknown/disallowed suite
//! fail-closed rejection, signature length/cryptographic failures, and missing
//! or mistyped field rejections.
//!
//! Refs #10207, #9110.

use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    ED25519_PUBLIC_KEY_LEN, ED25519_SIGNATURE_LEN, KNOWN_SUITES, SIGNATURE_DOMAIN_PREFIX,
    SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry, known_suite, signing_preimage,
};
use proptest::prelude::*;

fn cbor_text_key_cmp(a: &(Value, Value), b: &(Value, Value)) -> std::cmp::Ordering {
    match (&a.0, &b.0) {
        (Value::Text(sa), Value::Text(sb)) => sa.len().cmp(&sb.len()).then_with(|| sa.cmp(sb)),
        _ => std::cmp::Ordering::Equal,
    }
}

fn canonical_map(mut entries: Vec<(Value, Value)>) -> Value {
    entries.sort_by(cbor_text_key_cmp);
    Value::Map(entries)
}

#[allow(clippy::too_many_arguments)]
fn make_body_entries(
    suite: Value,
    key_id: &str,
    event_id: &[u8],
    object_id: &[u8],
    payload_digest: &[u8],
    payload_len: u64,
    issued_at: u64,
    scope: &str,
    signer_id: Option<&str>,
    sequence: Option<u64>,
    parent_ids: &[Vec<u8>],
) -> Vec<(Value, Value)> {
    let mut entries = vec![
        (Value::Text(String::from("suite")), suite),
        (
            Value::Text(String::from("key_id")),
            Value::Text(key_id.to_owned()),
        ),
        (
            Value::Text(String::from("event_id")),
            Value::Bytes(event_id.to_vec()),
        ),
        (
            Value::Text(String::from("object_id")),
            Value::Bytes(object_id.to_vec()),
        ),
        (
            Value::Text(String::from("payload_digest")),
            Value::Bytes(payload_digest.to_vec()),
        ),
        (
            Value::Text(String::from("payload_len")),
            Value::UInt(payload_len),
        ),
        (
            Value::Text(String::from("issued_at")),
            Value::UInt(issued_at),
        ),
        (
            Value::Text(String::from("scope")),
            Value::Text(scope.to_owned()),
        ),
    ];
    if let Some(sid) = signer_id {
        entries.push((
            Value::Text(String::from("signer_id")),
            Value::Text(sid.to_owned()),
        ));
    }
    if let Some(seq) = sequence {
        entries.push((Value::Text(String::from("sequence")), Value::UInt(seq)));
    }
    if !parent_ids.is_empty() {
        entries.push((
            Value::Text(String::from("parent_ids")),
            Value::Array(
                parent_ids
                    .iter()
                    .map(|p| Value::Bytes(p.clone()))
                    .collect(),
            ),
        ));
    }
    entries
}

fn sign_envelope(
    seed: [u8; 32],
    body_entries: Vec<(Value, Value)>,
) -> Result<(Vec<u8>, [u8; ED25519_PUBLIC_KEY_LEN]), String> {
    let sk = SigningKey::from_bytes(&seed);
    let pk = sk.verifying_key().to_bytes();
    let body_bytes =
        encode_canonical(&canonical_map(body_entries.clone())).map_err(|e| format!("{e}"))?;
    let preimage = signing_preimage(&body_bytes);
    let sig = sk.sign(&preimage);
    let mut full = body_entries;
    full.push((
        Value::Text(String::from("signature")),
        Value::Bytes(sig.to_bytes().to_vec()),
    ));
    let full_bytes = encode_canonical(&canonical_map(full)).map_err(|e| format!("{e}"))?;
    Ok((full_bytes, pk))
}

proptest! {
    #[test]
    fn suite_registry_allowlist_and_known_suite_boundary(id in any::<u16>()) {
        prop_assert_eq!(KNOWN_SUITES.len(), 1);
        prop_assert_eq!(known_suite(id).is_some(), id == SUITE_ED25519_DET_CBOR_V1);

        let v1 = SuiteRegistry::v1();
        prop_assert_eq!(v1.len(), 1);
        prop_assert!(!v1.is_empty());
        prop_assert_eq!(v1.allowed(), &[SUITE_ED25519_DET_CBOR_V1]);
        prop_assert_eq!(v1.allows(id), id == SUITE_ED25519_DET_CBOR_V1);

        let empty = SuiteRegistry::with_allowlist(&[]);
        prop_assert_eq!(empty.len(), 0);
        prop_assert!(empty.is_empty());
        prop_assert!(!empty.allows(id));
    }

    #[test]
    fn signing_preimage_prefix_separator_and_injectivity(
        a in prop::collection::vec(any::<u8>(), 0..96),
        b in prop::collection::vec(any::<u8>(), 0..96),
    ) {
        let pa = signing_preimage(&a);
        prop_assert!(pa.starts_with(SIGNATURE_DOMAIN_PREFIX));
        prop_assert_eq!(pa.get(SIGNATURE_DOMAIN_PREFIX.len()).copied(), Some(0u8));
        prop_assert_eq!(pa.len(), SIGNATURE_DOMAIN_PREFIX.len() + 1 + a.len());
        prop_assert_eq!(&pa[SIGNATURE_DOMAIN_PREFIX.len() + 1..], a.as_slice());

        let pb = signing_preimage(&b);
        prop_assert_eq!(pa == pb, a == b);
    }

    #[test]
    fn valid_envelope_roundtrip_and_disallowed_suite_fails_closed(
        seed in any::<[u8; 32]>(),
        key_id in "[a-z0-9_-]{1,20}",
        event_id in prop::collection::vec(any::<u8>(), 1..33),
        object_id in prop::collection::vec(any::<u8>(), 1..33),
        payload_digest in prop::collection::vec(any::<u8>(), 1..33),
        payload_len in any::<u64>(),
        issued_at in any::<u64>(),
        scope in "[a-z0-9/:._-]{1,24}",
        signer_id in proptest::option::of("[a-z0-9_-]{1,16}"),
        sequence in proptest::option::of(any::<u64>()),
        parent_ids in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..16), 0..4),
    ) {
        let entries = make_body_entries(
            Value::UInt(u64::from(SUITE_ED25519_DET_CBOR_V1)),
            &key_id,
            &event_id,
            &object_id,
            &payload_digest,
            payload_len,
            issued_at,
            &scope,
            signer_id.as_deref(),
            sequence,
            &parent_ids,
        );
        let (bytes, pk) = sign_envelope(seed, entries).map_err(TestCaseError::fail)?;

        let verified = SuiteRegistry::v1()
            .verify(&bytes, &pk)
            .map_err(|e| TestCaseError::fail(format!("unexpected verify error: {e}")))?;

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

        let err = SuiteRegistry::with_allowlist(&[]).verify(&bytes, &pk);
        prop_assert_eq!(
            err,
            Err(SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1))
        );
        if let Err(e) = err {
            prop_assert!(e.is_policy_rejection());
            prop_assert_eq!(e.label(), "disallowed_suite");
        }
    }

    #[test]
    fn unknown_suite_and_bad_signature_length_error_paths(
        seed in any::<[u8; 32]>(),
        bad_suite in prop_oneof![Just(0u64), 2u64..=u64::MAX],
        bad_sig_len in (0usize..=128usize).prop_filter("not 64", |l| *l != ED25519_SIGNATURE_LEN),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let pk = sk.verifying_key().to_bytes();

        let mut unknown_entries = make_body_entries(
            Value::UInt(bad_suite),
            "k1",
            b"ev1",
            b"obj1",
            b"dig1",
            10,
            100,
            "sync/test",
            None,
            None,
            &[],
        );
        unknown_entries.push((
            Value::Text(String::from("signature")),
            Value::Bytes(vec![0u8; ED25519_SIGNATURE_LEN]),
        ));
        let unknown_bytes = encode_canonical(&canonical_map(unknown_entries))
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let res_unknown = SuiteRegistry::v1().verify(&unknown_bytes, &pk);
        prop_assert_eq!(res_unknown, Err(SuiteError::UnknownSuite(bad_suite)));
        if let Err(e) = res_unknown {
            prop_assert!(e.is_policy_rejection());
            prop_assert_eq!(e.label(), "unknown_suite");
        }

        let mut bad_len_entries = make_body_entries(
            Value::UInt(u64::from(SUITE_ED25519_DET_CBOR_V1)),
            "k1",
            b"ev1",
            b"obj1",
            b"dig1",
            10,
            100,
            "sync/test",
            None,
            None,
            &[],
        );
        bad_len_entries.push((
            Value::Text(String::from("signature")),
            Value::Bytes(vec![0x55u8; bad_sig_len]),
        ));
        let bad_len_bytes = encode_canonical(&canonical_map(bad_len_entries))
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let res_len = SuiteRegistry::v1().verify(&bad_len_bytes, &pk);
        prop_assert_eq!(res_len, Err(SuiteError::BadSignatureLength(bad_sig_len)));
        if let Err(e) = res_len {
            prop_assert!(!e.is_policy_rejection());
            prop_assert_eq!(e.label(), "bad_signature_length");
        }
    }

    #[test]
    fn wrong_key_or_missing_field_rejects_cleanly(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        payload_len in any::<u64>(),
    ) {
        prop_assume!(seed_a != seed_b);
        let entries = make_body_entries(
            Value::UInt(u64::from(SUITE_ED25519_DET_CBOR_V1)),
            "k-primary",
            b"event-1",
            b"object-1",
            b"digest-1",
            payload_len,
            42,
            "sync/main",
            None,
            Some(1),
            &[],
        );
        let (bytes, _pk_a) = sign_envelope(seed_a, entries).map_err(TestCaseError::fail)?;
        let pk_b = SigningKey::from_bytes(&seed_b).verifying_key().to_bytes();

        let wrong_key = SuiteRegistry::v1().verify(&bytes, &pk_b);
        prop_assert_eq!(wrong_key, Err(SuiteError::InvalidSignature));
        if let Err(e) = wrong_key {
            prop_assert!(!e.is_policy_rejection());
            prop_assert_eq!(e.label(), "invalid_signature");
        }

        // Missing required `scope` field must fail with MissingField("scope").
        let mut missing_scope = vec![
            (
                Value::Text(String::from("suite")),
                Value::UInt(u64::from(SUITE_ED25519_DET_CBOR_V1)),
            ),
            (
                Value::Text(String::from("key_id")),
                Value::Text(String::from("k-primary")),
            ),
            (
                Value::Text(String::from("event_id")),
                Value::Bytes(b"e".to_vec()),
            ),
            (
                Value::Text(String::from("object_id")),
                Value::Bytes(b"o".to_vec()),
            ),
            (
                Value::Text(String::from("payload_digest")),
                Value::Bytes(b"d".to_vec()),
            ),
            (
                Value::Text(String::from("payload_len")),
                Value::UInt(payload_len),
            ),
            (Value::Text(String::from("issued_at")), Value::UInt(42)),
            (
                Value::Text(String::from("signature")),
                Value::Bytes(vec![0u8; ED25519_SIGNATURE_LEN]),
            ),
        ];
        missing_scope.sort_by(cbor_text_key_cmp);
        let missing_bytes = encode_canonical(&Value::Map(missing_scope))
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let res_missing = SuiteRegistry::v1().verify(&missing_bytes, &pk_b);
        prop_assert_eq!(res_missing, Err(SuiteError::MissingField("scope")));
    }
}
