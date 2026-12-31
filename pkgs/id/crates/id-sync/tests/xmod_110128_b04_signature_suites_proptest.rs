//! Property-based tests for `id_sync::federation::slices::b04_signature_suites`.
//!
//! Covers canonical-CBOR Ed25519 envelope verification, fail-closed suite
//! allowlist precedence, required and optional field type validation, detached
//! signature tamper sensitivity, domain-separated preimage construction, and
//! `SuiteError` classification invariants (Refs #10207, Refs #9110).

use std::cmp::Ordering;

use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    ED25519_PUBLIC_KEY_LEN, ED25519_SIGNATURE_LEN, KNOWN_SUITES, SIGNATURE_DOMAIN_PREFIX,
    SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry, known_suite, signing_preimage,
};
use proptest::prelude::*;

fn canonical_text_key_order(a: &(Value, Value), b: &(Value, Value)) -> Ordering {
    match (&a.0, &b.0) {
        (Value::Text(sa), Value::Text(sb)) => sa.len().cmp(&sb.len()).then_with(|| sa.cmp(sb)),
        _ => Ordering::Equal,
    }
}

fn sorted_map(mut entries: Vec<(Value, Value)>) -> Value {
    entries.sort_by(canonical_text_key_order);
    Value::Map(entries)
}

#[derive(Debug, Clone)]
struct EnvelopeInputs {
    seed: [u8; 32],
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

fn envelope_inputs_strategy() -> impl Strategy<Value = EnvelopeInputs> {
    (
        any::<[u8; 32]>(),
        "[a-z0-9_-]{1,24}",
        proptest::option::of("[a-z0-9_.:-]{1,24}"),
        proptest::collection::vec(any::<u8>(), 1..=32),
        proptest::collection::vec(any::<u8>(), 1..=32),
        proptest::option::of(any::<u64>()),
        proptest::collection::vec(proptest::collection::vec(any::<u8>(), 1..=16), 0..=4),
        any::<u64>(),
        proptest::collection::vec(any::<u8>(), 1..=32),
        any::<u64>(),
        "[a-z0-9_./:-]{1,24}",
    )
        .prop_map(
            |(
                seed,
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
                seed,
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

fn build_body_entries(inputs: &EnvelopeInputs, suite_value: Value) -> Vec<(Value, Value)> {
    let mut entries = vec![
        (Value::Text(String::from("suite")), suite_value),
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
        entries.push((
            Value::Text(String::from("parent_ids")),
            Value::Array(
                inputs
                    .parent_ids
                    .iter()
                    .map(|p| Value::Bytes(p.clone()))
                    .collect(),
            ),
        ));
    }

    entries
}

fn sign_envelope_entries(
    seed: [u8; 32],
    body_entries: Vec<(Value, Value)>,
) -> Result<(Vec<u8>, [u8; ED25519_PUBLIC_KEY_LEN]), String> {
    let signing_key = SigningKey::from_bytes(&seed);
    let public_key = signing_key.verifying_key().to_bytes();
    let body_bytes =
        encode_canonical(&sorted_map(body_entries.clone())).map_err(|e| format!("{e}"))?;
    let preimage = signing_preimage(&body_bytes);
    let sig = signing_key.sign(&preimage);

    let mut full = body_entries;
    full.push((
        Value::Text(String::from("signature")),
        Value::Bytes(sig.to_bytes().to_vec()),
    ));
    let envelope_bytes = encode_canonical(&sorted_map(full)).map_err(|e| format!("{e}"))?;
    Ok((envelope_bytes, public_key))
}

proptest! {
    /// Valid canonical-CBOR Ed25519 envelopes round-trip through `SuiteRegistry::v1().verify`
    /// and preserve every required and optional field identically.
    #[test]
    fn prop_valid_envelope_round_trip_preserves_all_fields(inputs in envelope_inputs_strategy()) {
        let body = build_body_entries(&inputs, Value::UInt(u64::from(SUITE_ED25519_DET_CBOR_V1)));
        let signed = sign_envelope_entries(inputs.seed, body);
        prop_assert!(signed.is_ok(), "signing canonical envelope must succeed");

        if let Ok((envelope_bytes, public_key)) = signed {
            let verified = SuiteRegistry::v1().verify(&envelope_bytes, &public_key);
            prop_assert!(verified.is_ok(), "v1 registry must verify validly signed envelope");

            if let Ok(env) = verified {
                prop_assert_eq!(env.suite, SUITE_ED25519_DET_CBOR_V1);
                prop_assert_eq!(env.key_id, inputs.key_id);
                prop_assert_eq!(env.signer_id, inputs.signer_id);
                prop_assert_eq!(env.event_id, inputs.event_id);
                prop_assert_eq!(env.object_id, inputs.object_id);
                prop_assert_eq!(env.sequence, inputs.sequence);
                prop_assert_eq!(env.parent_ids, inputs.parent_ids);
                prop_assert_eq!(env.issued_at, inputs.issued_at);
                prop_assert_eq!(env.payload_digest, inputs.payload_digest);
                prop_assert_eq!(env.payload_len, inputs.payload_len);
                prop_assert_eq!(env.scope, inputs.scope);
            }
        }
    }

    /// Suite policy checks run before field validation and cryptographic verification:
    /// unknown suites fail with `UnknownSuite` (including `u64 > u16::MAX`), and known
    /// suite v1 fails closed with `DisallowedSuite(1)` under an empty allowlist even
    /// when the detached signature length is malformed.
    #[test]
    fn prop_suite_policy_fails_closed_before_crypto(
        unknown_id in any::<u64>().prop_filter("must not be v1", |&id| id != u64::from(SUITE_ED25519_DET_CBOR_V1)),
        bad_sig_len in 0usize..16usize,
        public_key in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
    ) {
        let unknown_map = sorted_map(vec![
            (Value::Text(String::from("suite")), Value::UInt(unknown_id)),
            (Value::Text(String::from("signature")), Value::Bytes(vec![0u8; bad_sig_len])),
        ]);
        if let Ok(bytes) = encode_canonical(&unknown_map) {
            let err_v1 = SuiteRegistry::v1().verify(&bytes, &public_key);
            prop_assert_eq!(err_v1, Err(SuiteError::UnknownSuite(unknown_id)));

            let empty_reg = SuiteRegistry::with_allowlist(&[]);
            let err_empty = empty_reg.verify(&bytes, &public_key);
            prop_assert_eq!(err_empty, Err(SuiteError::UnknownSuite(unknown_id)));
        }

        let v1_map = sorted_map(vec![
            (
                Value::Text(String::from("suite")),
                Value::UInt(u64::from(SUITE_ED25519_DET_CBOR_V1)),
            ),
            (Value::Text(String::from("signature")), Value::Bytes(vec![0u8; bad_sig_len])),
        ]);
        if let Ok(bytes) = encode_canonical(&v1_map) {
            let empty_reg = SuiteRegistry::with_allowlist(&[]);
            prop_assert!(empty_reg.is_empty());
            prop_assert_eq!(empty_reg.len(), 0);
            prop_assert!(!empty_reg.allows(SUITE_ED25519_DET_CBOR_V1));

            let err = empty_reg.verify(&bytes, &public_key);
            prop_assert_eq!(err.as_ref().err(), Some(&SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1)));
            if let Err(e) = err {
                prop_assert!(e.is_policy_rejection());
                prop_assert_eq!(e.label(), "disallowed_suite");
            }
        }
    }

    /// Structural and field-level validation rejects non-map CBOR, trailing bytes,
    /// missing or non-bytes signatures, missing required fields, and wrong-typed
    /// required or optional fields with the exact typed `SuiteError`.
    #[test]
    fn prop_structural_and_field_type_rejections(
        inputs in envelope_inputs_strategy(),
        missing_idx in 0usize..7usize,
        trailing in proptest::collection::vec(any::<u8>(), 1..=8),
        non_map_val in any::<u64>(),
    ) {
        let signing_key = SigningKey::from_bytes(&inputs.seed);
        let public_key = signing_key.verifying_key().to_bytes();

        // 1. Non-map canonical CBOR top-level value -> WrongType("envelope").
        if let Ok(non_map_bytes) = encode_canonical(&Value::UInt(non_map_val)) {
            let res = SuiteRegistry::v1().verify(&non_map_bytes, &public_key);
            prop_assert_eq!(res, Err(SuiteError::WrongType("envelope")));
        }

        // 2. Trailing bytes appended to a valid canonical envelope -> Cbor(_).
        let body = build_body_entries(&inputs, Value::UInt(u64::from(SUITE_ED25519_DET_CBOR_V1)));
        if let Ok((mut env_bytes, pk)) = sign_envelope_entries(inputs.seed, body.clone()) {
            env_bytes.extend_from_slice(&trailing);
            let res = SuiteRegistry::v1().verify(&env_bytes, &pk);
            prop_assert!(matches!(res, Err(SuiteError::Cbor(_))));
        }

        // 3. Omitting `signature` or encoding it as Text -> MissingSignature.
        if let Ok(no_sig_bytes) = encode_canonical(&sorted_map(body.clone())) {
            let res = SuiteRegistry::v1().verify(&no_sig_bytes, &public_key);
            prop_assert_eq!(res, Err(SuiteError::MissingSignature));
        }
        let mut wrong_sig_type = body.clone();
        wrong_sig_type.push((
            Value::Text(String::from("signature")),
            Value::Text(String::from("not-bytes")),
        ));
        if let Ok(wrong_sig_bytes) = encode_canonical(&sorted_map(wrong_sig_type)) {
            let res = SuiteRegistry::v1().verify(&wrong_sig_bytes, &public_key);
            prop_assert_eq!(res, Err(SuiteError::MissingSignature));
        }

        // 4. Omitting each required non-suite field -> MissingField(name).
        let required_fields = [
            "key_id",
            "event_id",
            "object_id",
            "payload_digest",
            "payload_len",
            "issued_at",
            "scope",
        ];
        let dropped = required_fields[missing_idx];
        let mut pruned: Vec<(Value, Value)> = body
            .iter()
            .filter(|(k, _)| !matches!(k, Value::Text(s) if s == dropped))
            .cloned()
            .collect();
        pruned.push((
            Value::Text(String::from("signature")),
            Value::Bytes(vec![0u8; ED25519_SIGNATURE_LEN]),
        ));
        if let Ok(pruned_bytes) = encode_canonical(&sorted_map(pruned)) {
            let res = SuiteRegistry::v1().verify(&pruned_bytes, &public_key);
            prop_assert_eq!(res, Err(SuiteError::MissingField(dropped)));
        }

        // 5. Optional `parent_ids` array containing a non-Bytes item -> WrongType("parent_ids").
        let mut bad_parents: Vec<(Value, Value)> = body
            .into_iter()
            .filter(|(k, _)| !matches!(k, Value::Text(s) if s == "parent_ids"))
            .collect();
        bad_parents.push((
            Value::Text(String::from("parent_ids")),
            Value::Array(vec![Value::UInt(non_map_val)]),
        ));
        bad_parents.push((
            Value::Text(String::from("signature")),
            Value::Bytes(vec![0u8; ED25519_SIGNATURE_LEN]),
        ));
        if let Ok(bad_parents_bytes) = encode_canonical(&sorted_map(bad_parents)) {
            let res = SuiteRegistry::v1().verify(&bad_parents_bytes, &public_key);
            prop_assert_eq!(res, Err(SuiteError::WrongType("parent_ids")));
        }
    }

    /// Bad signature lengths fail with `BadSignatureLength(len)`; any single-bit flip
    /// in a valid signature, a different verifying key, or a signature made without
    /// `SIGNATURE_DOMAIN_PREFIX` fails with `InvalidSignature`.
    #[test]
    fn prop_signature_length_tamper_and_wrong_key_reject(
        inputs in envelope_inputs_strategy(),
        other_seed in any::<[u8; 32]>(),
        bad_len in (0usize..=128usize).prop_filter("not 64 bytes", |&l| l != ED25519_SIGNATURE_LEN),
        flip_byte_idx in 0usize..ED25519_SIGNATURE_LEN,
        flip_bit in 0u8..8u8,
    ) {
        let body = build_body_entries(&inputs, Value::UInt(u64::from(SUITE_ED25519_DET_CBOR_V1)));
        let signing_key = SigningKey::from_bytes(&inputs.seed);
        let public_key = signing_key.verifying_key().to_bytes();

        // 1. Malformed signature length -> BadSignatureLength(bad_len).
        let mut bad_len_entries = body.clone();
        bad_len_entries.push((
            Value::Text(String::from("signature")),
            Value::Bytes(vec![0xAAu8; bad_len]),
        ));
        if let Ok(bad_len_bytes) = encode_canonical(&sorted_map(bad_len_entries)) {
            let res = SuiteRegistry::v1().verify(&bad_len_bytes, &public_key);
            prop_assert_eq!(res, Err(SuiteError::BadSignatureLength(bad_len)));
        }

        // 2. Single-bit flip in the detached signature -> InvalidSignature.
        if let Ok(body_bytes) = encode_canonical(&sorted_map(body.clone())) {
            let preimage = signing_preimage(&body_bytes);
            let mut tampered_sig = signing_key.sign(&preimage).to_bytes();
            tampered_sig[flip_byte_idx] ^= 1u8 << flip_bit;

            let mut tampered_entries = body.clone();
            tampered_entries.push((
                Value::Text(String::from("signature")),
                Value::Bytes(tampered_sig.to_vec()),
            ));
            if let Ok(tampered_bytes) = encode_canonical(&sorted_map(tampered_entries)) {
                let res = SuiteRegistry::v1().verify(&tampered_bytes, &public_key);
                prop_assert_eq!(res, Err(SuiteError::InvalidSignature));
            }

            // 3. Signing raw canonical body without SIGNATURE_DOMAIN_PREFIX -> InvalidSignature.
            let raw_sig = signing_key.sign(&body_bytes).to_bytes();
            let mut raw_entries = body.clone();
            raw_entries.push((
                Value::Text(String::from("signature")),
                Value::Bytes(raw_sig.to_vec()),
            ));
            if let Ok(raw_env_bytes) = encode_canonical(&sorted_map(raw_entries)) {
                let res = SuiteRegistry::v1().verify(&raw_env_bytes, &public_key);
                prop_assert_eq!(res, Err(SuiteError::InvalidSignature));
            }
        }

        // 4. Verifying a valid envelope with a different key -> InvalidSignature.
        let other_pk = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();
        prop_assume!(other_pk != public_key);
        if let Ok((valid_bytes, _)) = sign_envelope_entries(inputs.seed, body) {
            let res = SuiteRegistry::v1().verify(&valid_bytes, &other_pk);
            prop_assert_eq!(res, Err(SuiteError::InvalidSignature));
        }
    }

    /// `signing_preimage` is injective with exact `SIGNATURE_DOMAIN_PREFIX || 0u8 || body`
    /// framing, and `known_suite` / `SuiteRegistry` metadata invariants hold across all `u16`.
    #[test]
    fn prop_preimage_framing_and_suite_metadata_invariants(
        body_a in proptest::collection::vec(any::<u8>(), 0..=128),
        body_b in proptest::collection::vec(any::<u8>(), 0..=128),
        suite_id in any::<u16>(),
    ) {
        let pre_a = signing_preimage(&body_a);
        let pre_b = signing_preimage(&body_b);

        prop_assert_eq!(pre_a.len(), SIGNATURE_DOMAIN_PREFIX.len() + 1 + body_a.len());
        prop_assert!(pre_a.starts_with(SIGNATURE_DOMAIN_PREFIX));
        prop_assert_eq!(pre_a[SIGNATURE_DOMAIN_PREFIX.len()], 0u8);
        prop_assert_eq!(&pre_a[SIGNATURE_DOMAIN_PREFIX.len() + 1..], body_a.as_slice());
        prop_assert_eq!(pre_a == pre_b, body_a == body_b);

        prop_assert_eq!(KNOWN_SUITES.len(), 1);
        let found = known_suite(suite_id);
        prop_assert_eq!(found.is_some(), suite_id == SUITE_ED25519_DET_CBOR_V1);
        if let Some(suite) = found {
            prop_assert_eq!(suite.id, SUITE_ED25519_DET_CBOR_V1);
            prop_assert_eq!(suite.name, "ed25519-det-cbor-v1");
        }

        let v1 = SuiteRegistry::v1();
        prop_assert_eq!(v1.allowed(), &[SUITE_ED25519_DET_CBOR_V1]);
        prop_assert_eq!(v1.allows(suite_id), suite_id == SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(v1.len(), 1);
        prop_assert!(!v1.is_empty());
    }
}
