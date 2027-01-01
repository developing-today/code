#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_sync::federation::slices::b04_signature_suites` (Run 75 audit, Refs #4406).

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    ED25519_PUBLIC_KEY_LEN, ED25519_SIGNATURE_LEN, KNOWN_SUITES, SIGNATURE_DOMAIN_PREFIX,
    SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry, VerifiedEnvelope, known_suite,
    signing_preimage,
};
use proptest::prelude::*;

#[derive(Debug, Clone)]
struct EnvelopeInput {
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

fn envelope_input_strategy() -> impl Strategy<Value = EnvelopeInput> {
    (
        "[a-z0-9_:-]{1,20}",
        prop::option::of("[a-z0-9_.-]{1,16}"),
        prop::collection::vec(any::<u8>(), 1..33),
        prop::collection::vec(any::<u8>(), 1..33),
        prop::option::of(any::<u64>()),
        prop::collection::vec(prop::collection::vec(any::<u8>(), 0..16), 0..4),
        any::<u64>(),
        prop::collection::vec(any::<u8>(), 1..33),
        any::<u64>(),
        "[a-z0-9/._-]{1,20}",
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
            )| EnvelopeInput {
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

fn build_body_entries(input: &EnvelopeInput, suite_id: u64) -> Vec<(Value, Value)> {
    let mut entries = vec![
        (Value::Text("suite".to_owned()), Value::UInt(suite_id)),
        (
            Value::Text("key_id".to_owned()),
            Value::Text(input.key_id.clone()),
        ),
        (
            Value::Text("event_id".to_owned()),
            Value::Bytes(input.event_id.clone()),
        ),
        (
            Value::Text("object_id".to_owned()),
            Value::Bytes(input.object_id.clone()),
        ),
        (
            Value::Text("payload_digest".to_owned()),
            Value::Bytes(input.payload_digest.clone()),
        ),
        (
            Value::Text("payload_len".to_owned()),
            Value::UInt(input.payload_len),
        ),
        (
            Value::Text("issued_at".to_owned()),
            Value::UInt(input.issued_at),
        ),
        (
            Value::Text("scope".to_owned()),
            Value::Text(input.scope.clone()),
        ),
    ];
    if let Some(signer_id) = &input.signer_id {
        entries.push((
            Value::Text("signer_id".to_owned()),
            Value::Text(signer_id.clone()),
        ));
    }
    if let Some(sequence) = input.sequence {
        entries.push((Value::Text("sequence".to_owned()), Value::UInt(sequence)));
    }
    if !input.parent_ids.is_empty() {
        entries.push((
            Value::Text("parent_ids".to_owned()),
            Value::Array(input.parent_ids.iter().cloned().map(Value::Bytes).collect()),
        ));
    }
    entries
}

fn sign_entries(mut body_entries: Vec<(Value, Value)>, key: &SigningKey) -> Vec<u8> {
    let body_bytes = encode_canonical(&Value::Map(body_entries.clone())).unwrap();
    let sig = key.sign(&signing_preimage(&body_bytes)).to_bytes();
    body_entries.push((
        Value::Text("signature".to_owned()),
        Value::Bytes(sig.to_vec()),
    ));
    encode_canonical(&Value::Map(body_entries)).unwrap()
}

proptest! {
    #[test]
    fn signing_preimage_always_has_domain_prefix_and_zero_separator(
        body in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let preimage = signing_preimage(&body);
        prop_assert_eq!(preimage.len(), SIGNATURE_DOMAIN_PREFIX.len() + 1 + body.len());
        prop_assert!(preimage.starts_with(SIGNATURE_DOMAIN_PREFIX));
        prop_assert_eq!(preimage[SIGNATURE_DOMAIN_PREFIX.len()], 0u8);
        prop_assert_eq!(&preimage[SIGNATURE_DOMAIN_PREFIX.len() + 1..], body.as_slice());
    }

    #[test]
    fn valid_v1_envelopes_verify_and_round_trip_all_fields(
        key_seed in any::<[u8; 32]>(),
        input in envelope_input_strategy(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let pub_bytes: [u8; ED25519_PUBLIC_KEY_LEN] = key.verifying_key().to_bytes();
        let envelope = sign_entries(
            build_body_entries(&input, u64::from(SUITE_ED25519_DET_CBOR_V1)),
            &key,
        );

        let registry = SuiteRegistry::v1();
        prop_assert!(registry.allows(SUITE_ED25519_DET_CBOR_V1));
        prop_assert_eq!(registry.allowed(), &[SUITE_ED25519_DET_CBOR_V1]);
        prop_assert!(known_suite(SUITE_ED25519_DET_CBOR_V1).is_some());
        prop_assert_eq!(KNOWN_SUITES.len(), 1);

        let verified = registry.verify(&envelope, &pub_bytes).unwrap();
        let expected = VerifiedEnvelope {
            suite: SUITE_ED25519_DET_CBOR_V1,
            key_id: input.key_id,
            signer_id: input.signer_id,
            event_id: input.event_id,
            object_id: input.object_id,
            sequence: input.sequence,
            parent_ids: input.parent_ids,
            issued_at: input.issued_at,
            payload_digest: input.payload_digest,
            payload_len: input.payload_len,
            scope: input.scope,
        };
        prop_assert_eq!(verified, expected);
    }

    #[test]
    fn unknown_and_disallowed_suites_fail_closed_before_crypto(
        key_seed in any::<[u8; 32]>(),
        input in envelope_input_strategy(),
        unknown_suite_id in any::<u64>().prop_filter("must not be suite 1", |&id| {
            id != u64::from(SUITE_ED25519_DET_CBOR_V1)
        }),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let pub_bytes = key.verifying_key().to_bytes();

        // Unknown suite ID (including > u16::MAX) fails closed with UnknownSuite even with bogus signature length.
        let mut unknown_entries = build_body_entries(&input, unknown_suite_id);
        unknown_entries.push((
            Value::Text("signature".to_owned()),
            Value::Bytes(vec![0u8; 3]),
        ));
        let unknown_bytes = encode_canonical(&Value::Map(unknown_entries)).unwrap();
        let err = SuiteRegistry::v1()
            .verify(&unknown_bytes, &pub_bytes)
            .unwrap_err();
        prop_assert_eq!(err.clone(), SuiteError::UnknownSuite(unknown_suite_id));
        prop_assert!(err.is_policy_rejection());
        prop_assert_eq!(err.label(), "unknown_suite");

        // Known suite 1 rejected by empty allowlist fails closed with DisallowedSuite.
        let valid_v1 = sign_entries(
            build_body_entries(&input, u64::from(SUITE_ED25519_DET_CBOR_V1)),
            &key,
        );
        let retired = SuiteRegistry::with_allowlist(&[]);
        prop_assert!(!retired.allows(SUITE_ED25519_DET_CBOR_V1));
        let err = retired.verify(&valid_v1, &pub_bytes).unwrap_err();
        prop_assert_eq!(
            err.clone(),
            SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1)
        );
        prop_assert!(err.is_policy_rejection());
        prop_assert_eq!(err.label(), "disallowed_suite");
    }

    #[test]
    fn signature_tamper_wrong_key_and_bad_length_are_rejected(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        input in envelope_input_strategy(),
        bit_idx in 0usize..(ED25519_SIGNATURE_LEN * 8),
        bad_len in (0usize..96).prop_filter("must not be 64", |&len| len != ED25519_SIGNATURE_LEN),
    ) {
        prop_assume!(key_seed != other_seed);
        let key = SigningKey::from_bytes(&key_seed);
        let other = SigningKey::from_bytes(&other_seed);
        let pub_bytes = key.verifying_key().to_bytes();
        let other_pub = other.verifying_key().to_bytes();
        let registry = SuiteRegistry::v1();

        // 1. Wrong verifying key -> InvalidSignature
        let valid = sign_entries(
            build_body_entries(&input, u64::from(SUITE_ED25519_DET_CBOR_V1)),
            &key,
        );
        let err = registry.verify(&valid, &other_pub).unwrap_err();
        prop_assert_eq!(err.clone(), SuiteError::InvalidSignature);
        prop_assert!(!err.is_policy_rejection());

        // 2. Single-bit flip in detached signature -> InvalidSignature
        let mut body_entries = build_body_entries(&input, u64::from(SUITE_ED25519_DET_CBOR_V1));
        let body_bytes = encode_canonical(&Value::Map(body_entries.clone())).unwrap();
        let mut sig = key.sign(&signing_preimage(&body_bytes)).to_bytes();
        sig[bit_idx / 8] ^= 1u8 << (bit_idx % 8);
        body_entries.push((Value::Text("signature".to_owned()), Value::Bytes(sig.to_vec())));
        let flipped = encode_canonical(&Value::Map(body_entries)).unwrap();
        prop_assert_eq!(
            registry.verify(&flipped, &pub_bytes),
            Err(SuiteError::InvalidSignature)
        );

        // 3. Bad signature length -> BadSignatureLength
        let mut bad_len_entries = build_body_entries(&input, u64::from(SUITE_ED25519_DET_CBOR_V1));
        bad_len_entries.push((
            Value::Text("signature".to_owned()),
            Value::Bytes(vec![0xAA; bad_len]),
        ));
        let bad_len_bytes = encode_canonical(&Value::Map(bad_len_entries)).unwrap();
        prop_assert_eq!(
            registry.verify(&bad_len_bytes, &pub_bytes),
            Err(SuiteError::BadSignatureLength(bad_len))
        );

        // 4. Trailing byte on valid canonical CBOR -> Cbor(_)
        let mut trailing = valid;
        trailing.push(0x00);
        prop_assert!(matches!(
            registry.verify(&trailing, &pub_bytes),
            Err(SuiteError::Cbor(_))
        ));
    }

    #[test]
    fn missing_and_mistyped_fields_return_typed_errors(
        key_seed in any::<[u8; 32]>(),
        input in envelope_input_strategy(),
        drop_idx in 0usize..7,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let pub_bytes = key.verifying_key().to_bytes();
        let registry = SuiteRegistry::v1();

        // Missing signature -> MissingSignature
        let no_sig = encode_canonical(&Value::Map(build_body_entries(
            &input,
            u64::from(SUITE_ED25519_DET_CBOR_V1),
        )))
        .unwrap();
        prop_assert_eq!(
            registry.verify(&no_sig, &pub_bytes),
            Err(SuiteError::MissingSignature)
        );

        // Non-map top-level CBOR -> WrongType("envelope")
        let non_map = encode_canonical(&Value::Array(Vec::new())).unwrap();
        prop_assert_eq!(
            registry.verify(&non_map, &pub_bytes),
            Err(SuiteError::WrongType("envelope"))
        );

        // Drop one required post-suite field -> MissingField(name)
        let required_fields = [
            "key_id",
            "event_id",
            "object_id",
            "payload_digest",
            "payload_len",
            "issued_at",
            "scope",
        ];
        let dropped = required_fields[drop_idx];
        let filtered: Vec<(Value, Value)> =
            build_body_entries(&input, u64::from(SUITE_ED25519_DET_CBOR_V1))
                .into_iter()
                .filter(|(k, _)| !matches!(k, Value::Text(name) if name == dropped))
                .collect();
        let missing_env = sign_entries(filtered, &key);
        prop_assert_eq!(
            registry.verify(&missing_env, &pub_bytes),
            Err(SuiteError::MissingField(dropped))
        );

        // Wrong type inside optional parent_ids -> WrongType("parent_ids")
        let mut bad_parents: Vec<(Value, Value)> =
            build_body_entries(&input, u64::from(SUITE_ED25519_DET_CBOR_V1))
                .into_iter()
                .filter(|(k, _)| !matches!(k, Value::Text(name) if name == "parent_ids"))
                .collect();
        bad_parents.push((
            Value::Text("parent_ids".to_owned()),
            Value::Array(vec![Value::UInt(42)]),
        ));
        let bad_parents_env = sign_entries(bad_parents, &key);
        prop_assert_eq!(
            registry.verify(&bad_parents_env, &pub_bytes),
            Err(SuiteError::WrongType("parent_ids"))
        );
    }
}
