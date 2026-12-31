//! Property-based tests for `id_sync::federation::slices::b04_signature_suites`
//! (slice B04, Refs #10207, Refs #9110).
//!
//! Covers domain-separated signing preimage structure, registry allowlist
//! invariants, canonical-CBOR Ed25519 verification roundtrips (including
//! optional fields), tamper and wrong-key rejection, suite policy rejections,
//! missing/wrong-type field handling, and malformed/non-map CBOR fail-closed
//! behavior.

use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    ED25519_PUBLIC_KEY_LEN, ED25519_SIGNATURE_LEN, KNOWN_SUITES, SIGNATURE_DOMAIN_PREFIX,
    SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry, known_suite, signing_preimage,
};
use proptest::prelude::*;

fn text(s: &str) -> Value {
    Value::Text(s.to_owned())
}

fn bytes(b: &[u8]) -> Value {
    Value::Bytes(b.to_vec())
}

fn ascii_ident() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::char::range('a', 'z'), 1..=24)
        .prop_map(|chars| chars.into_iter().collect::<String>())
}

fn make_body_entries(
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
        (text("event_id"), bytes(event_id)),
        (text("object_id"), bytes(object_id)),
        (text("issued_at"), Value::UInt(issued_at)),
        (text("payload_digest"), bytes(payload_digest)),
        (text("payload_len"), Value::UInt(payload_len)),
        (text("scope"), text(scope)),
    ];
    if let Some(signer) = signer_id {
        entries.push((text("signer_id"), text(signer)));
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
    entries
}

fn sign_entries(
    entries: &[(Value, Value)],
    key: &SigningKey,
) -> Result<Vec<u8>, TestCaseError> {
    let body = Value::Map(entries.to_vec());
    let body_bytes = encode_canonical(&body)
        .map_err(|e| TestCaseError::fail(format!("canonical body encode failed: {e}")))?;
    let preimage = signing_preimage(&body_bytes);
    let sig = key.sign(&preimage).to_bytes();

    let mut full_entries = entries.to_vec();
    full_entries.push((text("signature"), Value::Bytes(sig.to_vec())));
    encode_canonical(&Value::Map(full_entries))
        .map_err(|e| TestCaseError::fail(format!("canonical envelope encode failed: {e}")))
}

proptest! {
    #[test]
    fn signing_preimage_prefix_separator_and_injectivity(
        body_a in proptest::collection::vec(any::<u8>(), 0..128),
        body_b in proptest::collection::vec(any::<u8>(), 0..128),
    ) {
        let pre_a = signing_preimage(&body_a);
        let pre_b = signing_preimage(&body_b);

        prop_assert_eq!(
            pre_a.len(),
            SIGNATURE_DOMAIN_PREFIX.len() + 1 + body_a.len()
        );
        prop_assert!(pre_a.starts_with(SIGNATURE_DOMAIN_PREFIX));
        prop_assert_eq!(pre_a[SIGNATURE_DOMAIN_PREFIX.len()], 0u8);
        prop_assert_eq!(&pre_a[SIGNATURE_DOMAIN_PREFIX.len() + 1..], body_a.as_slice());

        if body_a == body_b {
            prop_assert_eq!(pre_a, pre_b);
        } else {
            prop_assert_ne!(pre_a, pre_b);
        }
    }

    #[test]
    fn known_suite_and_registry_allowlist_invariants(suite_id in any::<u16>()) {
        let v1 = SuiteRegistry::v1();
        let empty = SuiteRegistry::with_allowlist(&[]);

        prop_assert_eq!(ED25519_PUBLIC_KEY_LEN, 32);
        prop_assert_eq!(ED25519_SIGNATURE_LEN, 64);
        prop_assert_eq!(v1.len(), 1);
        prop_assert!(!v1.is_empty());
        prop_assert_eq!(v1.allowed(), &[SUITE_ED25519_DET_CBOR_V1]);
        prop_assert_eq!(empty.len(), 0);
        prop_assert!(empty.is_empty());
        prop_assert!(!empty.allows(suite_id));

        let in_known = KNOWN_SUITES.iter().any(|s| s.id == suite_id);
        prop_assert_eq!(known_suite(suite_id).is_some(), in_known);
        prop_assert_eq!(v1.allows(suite_id), suite_id == SUITE_ED25519_DET_CBOR_V1);
    }

    #[test]
    fn signed_v1_envelope_roundtrips_all_fields(
        seed in any::<[u8; 32]>(),
        key_id in ascii_ident(),
        signer_id in proptest::option::of(ascii_ident()),
        event_id in proptest::collection::vec(any::<u8>(), 1..=32),
        object_id in proptest::collection::vec(any::<u8>(), 1..=32),
        sequence in proptest::option::of(any::<u64>()),
        parent_ids in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 1..=16), 0..=4),
        issued_at in any::<u64>(),
        payload_digest in proptest::collection::vec(any::<u8>(), 1..=32),
        payload_len in any::<u64>(),
        scope in ascii_ident(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let pk = key.verifying_key().to_bytes();
        let entries = make_body_entries(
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
        let envelope = sign_entries(&entries, &key)?;
        let verified = SuiteRegistry::v1()
            .verify(&envelope, &pk)
            .map_err(|e| TestCaseError::fail(format!("valid envelope failed verify: {e}")))?;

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
    fn tampering_body_or_verifying_with_wrong_key_rejects_signature(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        payload_len in any::<u64>(),
        issued_at in any::<u64>(),
    ) {
        prop_assume!(seed1 != seed2);
        let key1 = SigningKey::from_bytes(&seed1);
        let key2 = SigningKey::from_bytes(&seed2);
        let pk1 = key1.verifying_key().to_bytes();
        let pk2 = key2.verifying_key().to_bytes();

        let entries = make_body_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "key-1",
            None,
            &[1u8; 16],
            &[2u8; 16],
            None,
            &[],
            issued_at,
            &[3u8; 32],
            payload_len,
            "federation/test",
        );
        let envelope = sign_entries(&entries, &key1)?;

        let wrong_key_res = SuiteRegistry::v1().verify(&envelope, &pk2);
        prop_assert_eq!(wrong_key_res, Err(SuiteError::InvalidSignature));

        // Reuse the valid signature over a tampered payload_len.
        let body_bytes = encode_canonical(&Value::Map(entries.clone()))
            .map_err(|e| TestCaseError::fail(format!("body encode failed: {e}")))?;
        let sig = key1.sign(&signing_preimage(&body_bytes)).to_bytes();
        let mut tampered = entries;
        for (k, v) in &mut tampered {
            if *k == text("payload_len") {
                *v = Value::UInt(payload_len.wrapping_add(1));
            }
        }
        tampered.push((text("signature"), Value::Bytes(sig.to_vec())));
        let tampered_wire = encode_canonical(&Value::Map(tampered))
            .map_err(|e| TestCaseError::fail(format!("tampered encode failed: {e}")))?;

        let tampered_res = SuiteRegistry::v1().verify(&tampered_wire, &pk1);
        prop_assert_eq!(tampered_res, Err(SuiteError::InvalidSignature));
    }

    #[test]
    fn unknown_and_disallowed_suites_fail_closed_as_policy_rejections(
        seed in any::<[u8; 32]>(),
        unknown_suite in prop_oneof![Just(0u64), 2u64..=u64::MAX],
    ) {
        let key = SigningKey::from_bytes(&seed);
        let pk = key.verifying_key().to_bytes();

        let unknown_entries = make_body_entries(
            unknown_suite,
            "key-1",
            None,
            &[1u8; 8],
            &[2u8; 8],
            None,
            &[],
            100,
            &[3u8; 8],
            42,
            "scope",
        );
        let unknown_wire = sign_entries(&unknown_entries, &key)?;
        let Err(err) = SuiteRegistry::v1().verify(&unknown_wire, &pk) else {
            return Err(TestCaseError::fail("unknown suite must be rejected"));
        };
        prop_assert_eq!(&err, &SuiteError::UnknownSuite(unknown_suite));
        prop_assert!(err.is_policy_rejection());
        prop_assert_eq!(err.label(), "unknown_suite");

        let v1_entries = make_body_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "key-1",
            None,
            &[1u8; 8],
            &[2u8; 8],
            None,
            &[],
            100,
            &[3u8; 8],
            42,
            "scope",
        );
        let v1_wire = sign_entries(&v1_entries, &key)?;
        let empty_reg = SuiteRegistry::with_allowlist(&[]);
        let Err(disallowed_err) = empty_reg.verify(&v1_wire, &pk) else {
            return Err(TestCaseError::fail("disallowed suite must be rejected"));
        };
        prop_assert_eq!(
            &disallowed_err,
            &SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1)
        );
        prop_assert!(disallowed_err.is_policy_rejection());
        prop_assert_eq!(disallowed_err.label(), "disallowed_suite");
    }

    #[test]
    fn missing_or_bad_length_signature_fails_closed(
        seed in any::<[u8; 32]>(),
        bad_len in prop_oneof![0usize..64, 65usize..128],
    ) {
        let key = SigningKey::from_bytes(&seed);
        let pk = key.verifying_key().to_bytes();
        let base_entries = make_body_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "key-1",
            None,
            &[1u8; 8],
            &[2u8; 8],
            None,
            &[],
            100,
            &[3u8; 8],
            42,
            "scope",
        );

        let no_sig_wire = encode_canonical(&Value::Map(base_entries.clone()))
            .map_err(|e| TestCaseError::fail(format!("encode failed: {e}")))?;
        prop_assert_eq!(
            SuiteRegistry::v1().verify(&no_sig_wire, &pk),
            Err(SuiteError::MissingSignature)
        );

        let mut bad_sig_entries = base_entries;
        bad_sig_entries.push((text("signature"), Value::Bytes(vec![0xAA; bad_len])));
        let bad_sig_wire = encode_canonical(&Value::Map(bad_sig_entries))
            .map_err(|e| TestCaseError::fail(format!("encode failed: {e}")))?;
        prop_assert_eq!(
            SuiteRegistry::v1().verify(&bad_sig_wire, &pk),
            Err(SuiteError::BadSignatureLength(bad_len))
        );
    }

    #[test]
    fn omitting_any_required_field_returns_missing_field(
        seed in any::<[u8; 32]>(),
        field_idx in 0usize..7,
    ) {
        let required_names = [
            "key_id",
            "event_id",
            "object_id",
            "payload_digest",
            "payload_len",
            "issued_at",
            "scope",
        ];
        let missing = required_names[field_idx];
        let key = SigningKey::from_bytes(&seed);
        let pk = key.verifying_key().to_bytes();

        let mut entries = make_body_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "key-1",
            None,
            &[1u8; 8],
            &[2u8; 8],
            None,
            &[],
            100,
            &[3u8; 8],
            42,
            "scope",
        );
        entries.retain(|(k, _)| *k != text(missing));
        let wire = sign_entries(&entries, &key)?;

        let Err(err) = SuiteRegistry::v1().verify(&wire, &pk) else {
            return Err(TestCaseError::fail("missing required field must fail"));
        };
        prop_assert_eq!(&err, &SuiteError::MissingField(missing));
        prop_assert_eq!(err.label(), "missing_field");
        prop_assert!(!err.is_policy_rejection());
    }

    #[test]
    fn non_map_and_malformed_cbor_fail_closed(
        seed in any::<[u8; 32]>(),
        scalar in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let pk = key.verifying_key().to_bytes();

        let non_map = encode_canonical(&Value::UInt(scalar))
            .map_err(|e| TestCaseError::fail(format!("encode scalar failed: {e}")))?;
        prop_assert_eq!(
            SuiteRegistry::v1().verify(&non_map, &pk),
            Err(SuiteError::WrongType("envelope"))
        );

        let Err(empty_err) = SuiteRegistry::v1().verify(&[], &pk) else {
            return Err(TestCaseError::fail("empty bytes must fail CBOR decode"));
        };
        prop_assert_eq!(empty_err.label(), "cbor");
        prop_assert!(!empty_err.is_policy_rejection());
        prop_assert!(!empty_err.to_string().is_empty());
    }
}
