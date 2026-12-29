//! Property-based tests for `federation::slices::b04_signature_suites`
//! (Refs #10207, #4406).

use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    ED25519_SIGNATURE_LEN, SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519_DET_CBOR_V1, SuiteError,
    SuiteRegistry, known_suite, signing_preimage,
};
use proptest::prelude::*;

fn canonical_map(mut entries: Vec<(&'static str, Value)>) -> Value {
    entries.sort_by(|(a, _), (b, _)| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
    Value::Map(
        entries
            .into_iter()
            .map(|(k, v)| (Value::Text(k.to_string()), v))
            .collect(),
    )
}

#[allow(clippy::too_many_arguments)]
fn build_body_entries(
    suite_id: u64,
    key_id: String,
    scope: String,
    event_id: Vec<u8>,
    object_id: Vec<u8>,
    payload_digest: Vec<u8>,
    payload_len: u64,
    issued_at: u64,
    signer_id: Option<String>,
    sequence: Option<u64>,
    parent_ids: Vec<Vec<u8>>,
) -> Vec<(&'static str, Value)> {
    let mut entries = vec![
        ("suite", Value::UInt(suite_id)),
        ("key_id", Value::Text(key_id)),
        ("scope", Value::Text(scope)),
        ("event_id", Value::Bytes(event_id)),
        ("object_id", Value::Bytes(object_id)),
        ("payload_digest", Value::Bytes(payload_digest)),
        ("payload_len", Value::UInt(payload_len)),
        ("issued_at", Value::UInt(issued_at)),
    ];
    if let Some(sid) = signer_id {
        entries.push(("signer_id", Value::Text(sid)));
    }
    if let Some(seq) = sequence {
        entries.push(("sequence", Value::UInt(seq)));
    }
    if !parent_ids.is_empty() {
        entries.push((
            "parent_ids",
            Value::Array(parent_ids.into_iter().map(Value::Bytes).collect()),
        ));
    }
    entries
}

proptest! {
    #[test]
    fn prop_signing_preimage_and_v1_roundtrip_verify_and_tamper(
        seed in any::<[u8; 32]>(),
        key_id in "[a-z0-9_-]{1,16}",
        scope in "[a-z0-9/_-]{1,16}",
        event_id in prop::collection::vec(any::<u8>(), 1..=32),
        object_id in prop::collection::vec(any::<u8>(), 1..=32),
        payload_digest in prop::collection::vec(any::<u8>(), 1..=32),
        payload_len in any::<u64>(),
        issued_at in any::<u64>(),
        signer_id in proptest::option::of("[a-z0-9_-]{1,12}"),
        sequence in proptest::option::of(any::<u64>()),
        parent_ids in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=16), 0..=3),
        flip_idx in 0usize..ED25519_SIGNATURE_LEN,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let signing = SigningKey::from_bytes(&seed);
        let pk = signing.verifying_key().to_bytes();

        let body_entries = build_body_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            key_id.clone(),
            scope.clone(),
            event_id.clone(),
            object_id.clone(),
            payload_digest.clone(),
            payload_len,
            issued_at,
            signer_id.clone(),
            sequence,
            parent_ids.clone(),
        );
        let body_val = canonical_map(body_entries.clone());
        let Ok(body_bytes) = encode_canonical(&body_val) else {
            return Err(TestCaseError::fail("canonical body encoding failed"));
        };

        let preimage = signing_preimage(&body_bytes);
        prop_assert_eq!(
            preimage.len(),
            SIGNATURE_DOMAIN_PREFIX.len() + 1 + body_bytes.len()
        );
        prop_assert!(preimage.starts_with(SIGNATURE_DOMAIN_PREFIX));
        prop_assert_eq!(preimage[SIGNATURE_DOMAIN_PREFIX.len()], 0);
        prop_assert_eq!(&preimage[SIGNATURE_DOMAIN_PREFIX.len() + 1..], body_bytes.as_slice());

        let sig_bytes = signing.sign(&preimage).to_bytes();
        let mut full_entries = body_entries.clone();
        full_entries.push(("signature", Value::Bytes(sig_bytes.to_vec())));
        let Ok(env_bytes) = encode_canonical(&canonical_map(full_entries)) else {
            return Err(TestCaseError::fail("canonical envelope encoding failed"));
        };

        let registry = SuiteRegistry::v1();
        let Ok(verified) = registry.verify(&env_bytes, &pk) else {
            return Err(TestCaseError::fail("expected valid v1 envelope"));
        };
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

        // Flipping any signature byte fails with InvalidSignature.
        let mut bad_sig = sig_bytes;
        bad_sig[flip_idx] ^= flip_mask;
        let mut bad_entries = body_entries;
        bad_entries.push(("signature", Value::Bytes(bad_sig.to_vec())));
        let Ok(bad_env) = encode_canonical(&canonical_map(bad_entries)) else {
            return Err(TestCaseError::fail("canonical bad envelope encoding failed"));
        };
        prop_assert_eq!(
            registry.verify(&bad_env, &pk),
            Err(SuiteError::InvalidSignature)
        );
    }

    #[test]
    fn prop_suite_registry_allowlist_and_policy_fail_closed(
        seed in any::<[u8; 32]>(),
        suite_id in any::<u16>(),
        unknown_suite in 2u16..=u16::MAX,
    ) {
        let v1 = SuiteRegistry::v1();
        prop_assert_eq!(v1.allows(suite_id), suite_id == SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(known_suite(suite_id).is_some(), suite_id == SUITE_ED25519_DET_CBOR_V1);

        let signing = SigningKey::from_bytes(&seed);
        let pk = signing.verifying_key().to_bytes();

        // Valid v1 envelope fails closed against empty allowlist.
        let body_entries = build_body_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k1".to_string(),
            "s1".to_string(),
            vec![1],
            vec![2],
            vec![3],
            10,
            100,
            None,
            None,
            Vec::new(),
        );
        let Ok(body_bytes) = encode_canonical(&canonical_map(body_entries.clone())) else {
            return Err(TestCaseError::fail("encode body failed"));
        };
        let sig = signing.sign(&signing_preimage(&body_bytes)).to_bytes();
        let mut env_entries = body_entries;
        env_entries.push(("signature", Value::Bytes(sig.to_vec())));
        let Ok(env_bytes) = encode_canonical(&canonical_map(env_entries)) else {
            return Err(TestCaseError::fail("encode env failed"));
        };

        let empty = SuiteRegistry::with_allowlist(&[]);
        let err = empty.verify(&env_bytes, &pk);
        prop_assert_eq!(&err, &Err(SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1)));
        if let Err(ref e) = err {
            prop_assert!(e.is_policy_rejection());
            prop_assert_eq!(e.label(), "disallowed_suite");
        }

        // Unknown suite fails closed before signature check.
        let mut unk_entries = build_body_entries(
            u64::from(unknown_suite),
            "k1".to_string(),
            "s1".to_string(),
            vec![1],
            vec![2],
            vec![3],
            10,
            100,
            None,
            None,
            Vec::new(),
        );
        unk_entries.push(("signature", Value::Bytes(vec![0u8; ED25519_SIGNATURE_LEN])));
        let Ok(unk_bytes) = encode_canonical(&canonical_map(unk_entries)) else {
            return Err(TestCaseError::fail("encode unknown suite failed"));
        };
        let unk_err = v1.verify(&unk_bytes, &pk);
        prop_assert_eq!(&unk_err, &Err(SuiteError::UnknownSuite(u64::from(unknown_suite))));
        if let Err(ref e) = unk_err {
            prop_assert!(e.is_policy_rejection());
            prop_assert_eq!(e.label(), "unknown_suite");
        }
    }

    #[test]
    fn prop_bad_signature_length_and_missing_signature_rejected(
        seed in any::<[u8; 32]>(),
        sig_len in (0usize..=128).prop_filter("not 64 bytes", |&l| l != ED25519_SIGNATURE_LEN),
    ) {
        let signing = SigningKey::from_bytes(&seed);
        let pk = signing.verifying_key().to_bytes();
        let v1 = SuiteRegistry::v1();

        let base_entries = build_body_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k1".to_string(),
            "s1".to_string(),
            vec![1],
            vec![2],
            vec![3],
            10,
            100,
            None,
            None,
            Vec::new(),
        );

        // Missing signature -> MissingSignature
        let Ok(missing_bytes) = encode_canonical(&canonical_map(base_entries.clone())) else {
            return Err(TestCaseError::fail("encode missing sig failed"));
        };
        prop_assert_eq!(v1.verify(&missing_bytes, &pk), Err(SuiteError::MissingSignature));

        // Wrong signature length -> BadSignatureLength(sig_len)
        let mut bad_len_entries = base_entries;
        bad_len_entries.push(("signature", Value::Bytes(vec![0xAA; sig_len])));
        let Ok(bad_len_bytes) = encode_canonical(&canonical_map(bad_len_entries)) else {
            return Err(TestCaseError::fail("encode bad len failed"));
        };
        let err = v1.verify(&bad_len_bytes, &pk);
        prop_assert_eq!(&err, &Err(SuiteError::BadSignatureLength(sig_len)));
        if let Err(ref e) = err {
            prop_assert!(!e.is_policy_rejection());
            prop_assert_eq!(e.label(), "bad_signature_length");
        }
    }
}
