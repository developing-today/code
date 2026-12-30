//! Property-based tests for `b04_signature_suites` (Refs #10207, Refs #4406).

use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    ED25519_SIGNATURE_LEN, KNOWN_SUITES, SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519_DET_CBOR_V1,
    SuiteError, SuiteRegistry, known_suite, signing_preimage,
};
use proptest::prelude::*;

#[derive(Debug, Clone)]
struct EnvelopeInputs {
    suite: u64,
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

fn build_body_entries(inputs: &EnvelopeInputs) -> Vec<(Value, Value)> {
    let mut entries = vec![
        (
            Value::Text(String::from("suite")),
            Value::UInt(inputs.suite),
        ),
        (
            Value::Text(String::from("key_id")),
            Value::Text(inputs.key_id.clone()),
        ),
        (
            Value::Text(String::from("event_id")),
            Value::Bytes(inputs.event_id.clone()),
        ),
        (
            Value::Text(String::from("object_id")),
            Value::Bytes(inputs.object_id.clone()),
        ),
        (
            Value::Text(String::from("payload_digest")),
            Value::Bytes(inputs.payload_digest.clone()),
        ),
        (
            Value::Text(String::from("payload_len")),
            Value::UInt(inputs.payload_len),
        ),
        (
            Value::Text(String::from("issued_at")),
            Value::UInt(inputs.issued_at),
        ),
        (
            Value::Text(String::from("scope")),
            Value::Text(inputs.scope.clone()),
        ),
    ];
    if let Some(ref signer_id) = inputs.signer_id {
        entries.push((
            Value::Text(String::from("signer_id")),
            Value::Text(signer_id.clone()),
        ));
    }
    if let Some(seq) = inputs.sequence {
        entries.push((Value::Text(String::from("sequence")), Value::UInt(seq)));
    }
    if !inputs.parent_ids.is_empty() {
        let parents = inputs
            .parent_ids
            .iter()
            .cloned()
            .map(Value::Bytes)
            .collect();
        entries.push((
            Value::Text(String::from("parent_ids")),
            Value::Array(parents),
        ));
    }
    entries
}

fn sign_envelope(
    signing_key: &SigningKey,
    inputs: &EnvelopeInputs,
    override_signature: Option<Vec<u8>>,
) -> Option<Vec<u8>> {
    let mut entries = build_body_entries(inputs);
    let body_bytes = encode_canonical(&Value::Map(entries.clone())).ok()?;
    let sig_bytes = match override_signature {
        Some(bytes) => bytes,
        None => {
            let preimage = signing_preimage(&body_bytes);
            signing_key.sign(&preimage).to_bytes().to_vec()
        }
    };
    entries.push((
        Value::Text(String::from("signature")),
        Value::Bytes(sig_bytes),
    ));
    encode_canonical(&Value::Map(entries)).ok()
}

fn ascii_ident() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::char::range('a', 'z'), 1..=16)
        .prop_map(|chars| chars.into_iter().collect())
}

fn envelope_inputs_strategy() -> impl Strategy<Value = EnvelopeInputs> {
    (
        ascii_ident(),
        proptest::option::of(ascii_ident()),
        proptest::collection::vec(any::<u8>(), 1..=32),
        proptest::collection::vec(any::<u8>(), 1..=32),
        proptest::option::of(any::<u64>()),
        proptest::collection::vec(proptest::collection::vec(any::<u8>(), 1..=16), 0..=4),
        any::<u64>(),
        proptest::collection::vec(any::<u8>(), 1..=32),
        any::<u64>(),
        ascii_ident(),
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
            )| EnvelopeInputs {
                suite: u64::from(SUITE_ED25519_DET_CBOR_V1),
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
    fn signing_preimage_frames_domain_prefix_and_is_injective(
        body_a in proptest::collection::vec(any::<u8>(), 0..=128),
        body_b in proptest::collection::vec(any::<u8>(), 0..=128),
    ) {
        let pre_a = signing_preimage(&body_a);
        let expected_len = SIGNATURE_DOMAIN_PREFIX
            .len()
            .saturating_add(1)
            .saturating_add(body_a.len());
        prop_assert_eq!(pre_a.len(), expected_len);
        prop_assert!(pre_a.starts_with(SIGNATURE_DOMAIN_PREFIX));
        prop_assert_eq!(pre_a.get(SIGNATURE_DOMAIN_PREFIX.len()).copied(), Some(0u8));
        prop_assert!(pre_a.ends_with(&body_a));

        let pre_b = signing_preimage(&body_b);
        prop_assert_eq!(pre_a == pre_b, body_a == body_b);
    }

    #[test]
    fn known_suite_and_registry_allowlist_invariants(id in any::<u16>()) {
        let known = known_suite(id);
        let in_const = KNOWN_SUITES.iter().any(|s| s.id == id);
        prop_assert_eq!(known.is_some(), in_const);

        let v1 = SuiteRegistry::v1();
        prop_assert_eq!(v1.len(), 1);
        prop_assert!(!v1.is_empty());
        prop_assert_eq!(v1.allows(id), id == SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(v1.allowed(), [SUITE_ED25519_DET_CBOR_V1].as_slice());

        let empty = SuiteRegistry::with_allowlist(&[]);
        prop_assert!(empty.is_empty());
        prop_assert_eq!(empty.len(), 0);
        prop_assert!(!empty.allows(id));
    }

    #[test]
    fn signed_canonical_envelope_roundtrips_through_v1_registry(
        seed in any::<[u8; 32]>(),
        inputs in envelope_inputs_strategy(),
    ) {
        let signing_key = SigningKey::from_bytes(&seed);
        let public_key = signing_key.verifying_key().to_bytes();
        let Some(encoded) = sign_envelope(&signing_key, &inputs, None) else {
            prop_assert!(false, "canonical encoding of valid map must succeed");
            return Ok(());
        };

        let verified = match SuiteRegistry::v1().verify(&encoded, &public_key) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "valid signed envelope must verify, got {err}");
                return Ok(());
            }
        };

        prop_assert_eq!(verified.suite, SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(verified.key_id, inputs.key_id);
        prop_assert_eq!(verified.signer_id, inputs.signer_id);
        prop_assert_eq!(verified.event_id, inputs.event_id);
        prop_assert_eq!(verified.object_id, inputs.object_id);
        prop_assert_eq!(verified.sequence, inputs.sequence);
        prop_assert_eq!(verified.parent_ids, inputs.parent_ids);
        prop_assert_eq!(verified.issued_at, inputs.issued_at);
        prop_assert_eq!(verified.payload_digest, inputs.payload_digest);
        prop_assert_eq!(verified.payload_len, inputs.payload_len);
        prop_assert_eq!(verified.scope, inputs.scope);
    }

    #[test]
    fn policy_and_unknown_suite_rejections_fail_closed(
        seed in any::<[u8; 32]>(),
        mut inputs in envelope_inputs_strategy(),
        unknown_id in any::<u64>().prop_filter("must not be v1 suite", |&id| {
            id != u64::from(SUITE_ED25519_DET_CBOR_V1)
        }),
    ) {
        let signing_key = SigningKey::from_bytes(&seed);
        let public_key = signing_key.verifying_key().to_bytes();

        let Some(v1_encoded) = sign_envelope(&signing_key, &inputs, None) else {
            prop_assert!(false, "canonical encoding must succeed");
            return Ok(());
        };
        let retired = SuiteRegistry::with_allowlist(&[]).verify(&v1_encoded, &public_key);
        prop_assert_eq!(&retired, &Err(SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1)));
        if let Err(err) = retired {
            prop_assert!(err.is_policy_rejection());
            prop_assert_eq!(err.label(), "disallowed_suite");
        }

        inputs.suite = unknown_id;
        let Some(unknown_encoded) = sign_envelope(&signing_key, &inputs, None) else {
            prop_assert!(false, "canonical encoding must succeed");
            return Ok(());
        };
        let unknown_res = SuiteRegistry::v1().verify(&unknown_encoded, &public_key);
        prop_assert_eq!(&unknown_res, &Err(SuiteError::UnknownSuite(unknown_id)));
        if let Err(err) = unknown_res {
            prop_assert!(err.is_policy_rejection());
            prop_assert_eq!(err.label(), "unknown_suite");
        }
    }

    #[test]
    fn tampered_signature_wrong_key_and_bad_lengths_are_rejected(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        inputs in envelope_inputs_strategy(),
        flip_idx in 0usize..ED25519_SIGNATURE_LEN,
        flip_mask in 1u8..=u8::MAX,
        bad_len in (0usize..=96).prop_filter("non-64 signature length", |&l| l != ED25519_SIGNATURE_LEN),
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let pk_a = key_a.verifying_key().to_bytes();
        let key_b = SigningKey::from_bytes(&seed_b);
        let pk_b = key_b.verifying_key().to_bytes();

        let body_entries = build_body_entries(&inputs);
        let Ok(body_bytes) = encode_canonical(&Value::Map(body_entries)) else {
            prop_assert!(false, "body encoding must succeed");
            return Ok(());
        };
        let mut sig = key_a.sign(&signing_preimage(&body_bytes)).to_bytes().to_vec();
        if let Some(byte) = sig.get_mut(flip_idx) {
            *byte ^= flip_mask;
        }
        let Some(tampered_encoded) = sign_envelope(&key_a, &inputs, Some(sig)) else {
            prop_assert!(false, "tampered envelope encoding must succeed");
            return Ok(());
        };
        let tampered_res = SuiteRegistry::v1().verify(&tampered_encoded, &pk_a);
        prop_assert_eq!(tampered_res, Err(SuiteError::InvalidSignature));

        let Some(bad_len_encoded) = sign_envelope(&key_a, &inputs, Some(vec![0x55u8; bad_len])) else {
            prop_assert!(false, "bad-length envelope encoding must succeed");
            return Ok(());
        };
        let bad_len_res = SuiteRegistry::v1().verify(&bad_len_encoded, &pk_a);
        prop_assert_eq!(bad_len_res, Err(SuiteError::BadSignatureLength(bad_len)));

        if pk_a != pk_b {
            let Some(valid_encoded) = sign_envelope(&key_a, &inputs, None) else {
                prop_assert!(false, "valid envelope encoding must succeed");
                return Ok(());
            };
            let wrong_key_res = SuiteRegistry::v1().verify(&valid_encoded, &pk_b);
            prop_assert_eq!(wrong_key_res, Err(SuiteError::InvalidSignature));
        }
    }

    #[test]
    fn missing_signature_and_arbitrary_bytes_never_panic(
        seed in any::<[u8; 32]>(),
        inputs in envelope_inputs_strategy(),
        raw_bytes in proptest::collection::vec(any::<u8>(), 0..=128),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let pk = key.verifying_key().to_bytes();

        let body_only = build_body_entries(&inputs);
        if let Ok(encoded_no_sig) = encode_canonical(&Value::Map(body_only)) {
            let res = SuiteRegistry::v1().verify(&encoded_no_sig, &pk);
            prop_assert_eq!(res, Err(SuiteError::MissingSignature));
        }

        let _ = SuiteRegistry::v1().verify(&raw_bytes, &pk);
    }
}
