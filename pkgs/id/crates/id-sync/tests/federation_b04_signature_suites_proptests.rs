//! Property-based tests for `id_sync::federation::slices::b04_signature_suites`
//! covering allowlist enforcement, canonical CBOR envelope verification,
//! preimage injectivity, and fail-closed error paths (Refs #4406, Refs #20785).

use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    ED25519_PUBLIC_KEY_LEN, ED25519_SIGNATURE_LEN, KNOWN_SUITES, SIGNATURE_DOMAIN_PREFIX,
    SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry, known_suite, signing_preimage,
};
use proptest::prelude::*;

fn cbor_key_cmp(a: &(Value, Value), b: &(Value, Value)) -> std::cmp::Ordering {
    match (&a.0, &b.0) {
        (Value::Text(sa), Value::Text(sb)) => sa.len().cmp(&sb.len()).then_with(|| sa.cmp(sb)),
        _ => std::cmp::Ordering::Equal,
    }
}

fn canonical_map(mut entries: Vec<(Value, Value)>) -> Value {
    entries.sort_by(cbor_key_cmp);
    Value::Map(entries)
}

#[allow(clippy::too_many_arguments)]
fn build_body_entries(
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
                    .map(|id| Value::Bytes(id.clone()))
                    .collect(),
            ),
        ));
    }
    entries
}

fn sign_entries(
    seed: [u8; 32],
    body_entries: Vec<(Value, Value)>,
) -> Result<(Vec<u8>, [u8; ED25519_PUBLIC_KEY_LEN]), String> {
    let signing_key = SigningKey::from_bytes(&seed);
    let public_key = signing_key.verifying_key().to_bytes();
    let body_value = canonical_map(body_entries.clone());
    let body_bytes = encode_canonical(&body_value).map_err(|err| format!("{err}"))?;
    let preimage = signing_preimage(&body_bytes);
    let sig = signing_key.sign(&preimage);

    let mut full_entries = body_entries;
    full_entries.push((
        Value::Text(String::from("signature")),
        Value::Bytes(sig.to_bytes().to_vec()),
    ));
    let full_bytes =
        encode_canonical(&canonical_map(full_entries)).map_err(|err| format!("{err}"))?;
    Ok((full_bytes, public_key))
}

proptest! {
    #[test]
    fn known_suite_and_registry_allowlist_invariants(id in any::<u16>()) {
        prop_assert_eq!(KNOWN_SUITES.len(), 1);
        prop_assert_eq!(known_suite(id).is_some(), id == SUITE_ED25519_DET_CBOR_V1);

        let v1 = SuiteRegistry::v1();
        prop_assert_eq!(v1.allows(id), id == SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(v1.allowed(), &[SUITE_ED25519_DET_CBOR_V1]);

        let empty = SuiteRegistry::with_allowlist(&[]);
        prop_assert!(!empty.allows(id));
        prop_assert!(empty.allowed().is_empty());
    }

    #[test]
    fn signing_preimage_has_domain_separator_and_is_injective(
        a in prop::collection::vec(any::<u8>(), 0..64),
        b in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let pa = signing_preimage(&a);
        let pb = signing_preimage(&b);
        prop_assert_eq!(pa.len(), SIGNATURE_DOMAIN_PREFIX.len() + 1 + a.len());
        prop_assert_eq!(&pa[..SIGNATURE_DOMAIN_PREFIX.len()], SIGNATURE_DOMAIN_PREFIX);
        prop_assert_eq!(pa[SIGNATURE_DOMAIN_PREFIX.len()], 0_u8);
        prop_assert_eq!(&pa[SIGNATURE_DOMAIN_PREFIX.len() + 1..], a.as_slice());
        prop_assert_eq!(pa == pb, a == b);
    }

    #[test]
    fn valid_v1_envelope_verifies_and_preserves_all_fields(
        seed in any::<[u8; 32]>(),
        key_id in "[a-z0-9_-]{1,24}",
        scope in "[a-z0-9:/_-]{1,24}",
        event_id in prop::collection::vec(any::<u8>(), 1..33),
        object_id in prop::collection::vec(any::<u8>(), 1..33),
        payload_digest in prop::collection::vec(any::<u8>(), 1..33),
        payload_len in any::<u64>(),
        issued_at in any::<u64>(),
        signer_id in prop::option::of("[a-z0-9_-]{1,16}"),
        sequence in prop::option::of(any::<u64>()),
        parent_ids in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..17), 0..4),
    ) {
        let entries = build_body_entries(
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
        let (bytes, pk) = match sign_entries(seed, entries) {
            Ok(pair) => pair,
            Err(err) => {
                prop_assert!(false, "sign_entries failed: {err}");
                unreachable!()
            }
        };
        let verified = match SuiteRegistry::v1().verify(&bytes, &pk) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "verify failed: {err}");
                unreachable!()
            }
        };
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
    fn disallowed_suite_fails_closed_before_signature_check(
        seed in any::<[u8; 32]>(),
        wrong_pk in any::<[u8; 32]>(),
    ) {
        let entries = build_body_entries(
            Value::UInt(u64::from(SUITE_ED25519_DET_CBOR_V1)),
            "k1",
            b"ev",
            b"obj",
            b"dig",
            10,
            100,
            "tenant/a",
            None,
            None,
            &[],
        );
        let (bytes, _pk) = match sign_entries(seed, entries) {
            Ok(pair) => pair,
            Err(err) => {
                prop_assert!(false, "sign_entries failed: {err}");
                unreachable!()
            }
        };
        let res = SuiteRegistry::with_allowlist(&[]).verify(&bytes, &wrong_pk);
        prop_assert_eq!(res, Err(SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1)));
    }

    #[test]
    fn unknown_suite_fails_closed_with_unknown_suite(
        seed in any::<[u8; 32]>(),
        suite_id in any::<u64>().prop_filter("non-v1", |id| *id != u64::from(SUITE_ED25519_DET_CBOR_V1)),
    ) {
        let entries = build_body_entries(
            Value::UInt(suite_id),
            "k1",
            b"ev",
            b"obj",
            b"dig",
            10,
            100,
            "tenant/a",
            None,
            None,
            &[],
        );
        let (bytes, pk) = match sign_entries(seed, entries) {
            Ok(pair) => pair,
            Err(err) => {
                prop_assert!(false, "sign_entries failed: {err}");
                unreachable!()
            }
        };
        let res = SuiteRegistry::v1().verify(&bytes, &pk);
        prop_assert_eq!(res, Err(SuiteError::UnknownSuite(suite_id)));
    }

    #[test]
    fn wrong_key_rejects_with_invalid_signature(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
    ) {
        let key_a = SigningKey::from_bytes(&seed_a).verifying_key().to_bytes();
        let key_b = SigningKey::from_bytes(&seed_b).verifying_key().to_bytes();
        prop_assume!(key_a != key_b);

        let entries = build_body_entries(
            Value::UInt(u64::from(SUITE_ED25519_DET_CBOR_V1)),
            "k1",
            b"ev",
            b"obj",
            b"dig",
            42,
            1_700_000_000,
            "scope",
            None,
            None,
            &[],
        );
        let (bytes, _pk_a) = match sign_entries(seed_a, entries) {
            Ok(pair) => pair,
            Err(err) => {
                prop_assert!(false, "sign_entries failed: {err}");
                unreachable!()
            }
        };
        let res = SuiteRegistry::v1().verify(&bytes, &key_b);
        prop_assert_eq!(res, Err(SuiteError::InvalidSignature));
    }

    #[test]
    fn bad_signature_length_rejects_with_typed_error(
        seed in any::<[u8; 32]>(),
        bad_sig in prop::collection::vec(any::<u8>(), 0..96)
            .prop_filter("non-64 len", |v| v.len() != ED25519_SIGNATURE_LEN),
    ) {
        let pk = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
        let mut entries = build_body_entries(
            Value::UInt(u64::from(SUITE_ED25519_DET_CBOR_V1)),
            "k1",
            b"ev",
            b"obj",
            b"dig",
            1,
            1,
            "scope",
            None,
            None,
            &[],
        );
        let bad_len = bad_sig.len();
        entries.push((Value::Text(String::from("signature")), Value::Bytes(bad_sig)));
        let bytes = match encode_canonical(&canonical_map(entries)) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "encode_canonical failed: {err}");
                unreachable!()
            }
        };
        let res = SuiteRegistry::v1().verify(&bytes, &pk);
        prop_assert_eq!(res, Err(SuiteError::BadSignatureLength(bad_len)));
    }

    #[test]
    fn missing_required_field_or_wrong_suite_type_rejects(
        seed in any::<[u8; 32]>(),
        field_idx in 0_usize..7_usize,
    ) {
        const REQUIRED: [&str; 7] = [
            "key_id",
            "event_id",
            "object_id",
            "payload_digest",
            "payload_len",
            "issued_at",
            "scope",
        ];
        let pk = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
        let dropped = REQUIRED[field_idx];
        let mut entries = build_body_entries(
            Value::UInt(u64::from(SUITE_ED25519_DET_CBOR_V1)),
            "k1",
            b"ev",
            b"obj",
            b"dig",
            1,
            1,
            "scope",
            None,
            None,
            &[],
        );
        entries.retain(|(k, _)| *k != Value::Text(dropped.to_owned()));
        entries.push((
            Value::Text(String::from("signature")),
            Value::Bytes(vec![0_u8; ED25519_SIGNATURE_LEN]),
        ));
        let bytes = match encode_canonical(&canonical_map(entries)) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "encode_canonical failed: {err}");
                unreachable!()
            }
        };
        prop_assert_eq!(
            SuiteRegistry::v1().verify(&bytes, &pk),
            Err(SuiteError::MissingField(dropped))
        );

        // String-typed suite must never be coerced to u16.
        let mut bad_suite_entries = build_body_entries(
            Value::Text(String::from("1")),
            "k1",
            b"ev",
            b"obj",
            b"dig",
            1,
            1,
            "scope",
            None,
            None,
            &[],
        );
        bad_suite_entries.push((
            Value::Text(String::from("signature")),
            Value::Bytes(vec![0_u8; ED25519_SIGNATURE_LEN]),
        ));
        let bad_suite_bytes = match encode_canonical(&canonical_map(bad_suite_entries)) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "encode_canonical failed: {err}");
                unreachable!()
            }
        };
        prop_assert_eq!(
            SuiteRegistry::v1().verify(&bad_suite_bytes, &pk),
            Err(SuiteError::WrongType("suite"))
        );
    }

    #[test]
    fn trailing_bytes_reject_as_cbor_error(
        seed in any::<[u8; 32]>(),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let entries = build_body_entries(
            Value::UInt(u64::from(SUITE_ED25519_DET_CBOR_V1)),
            "k1",
            b"ev",
            b"obj",
            b"dig",
            1,
            1,
            "scope",
            None,
            None,
            &[],
        );
        let (mut bytes, pk) = match sign_entries(seed, entries) {
            Ok(pair) => pair,
            Err(err) => {
                prop_assert!(false, "sign_entries failed: {err}");
                unreachable!()
            }
        };
        bytes.extend_from_slice(&trailing);
        let res = SuiteRegistry::v1().verify(&bytes, &pk);
        prop_assert!(matches!(res, Err(SuiteError::Cbor(_))));
    }
}
