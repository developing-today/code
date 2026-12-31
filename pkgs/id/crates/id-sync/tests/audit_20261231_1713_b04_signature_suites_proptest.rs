//! Property-based audit tests for `id_sync::federation::slices::b04_signature_suites`
//! (Crate Audit 1A `id-sync`, Run `20261231-1713`; `Refs #4406`, `Refs #25105`).
//!
//! Covers domain-separated `signing_preimage` injectivity, canonical-CBOR Ed25519
//! envelope verification round-trips across required and optional fields,
//! fail-closed suite allowlist policy precedence (`UnknownSuite`, `DisallowedSuite`),
//! signature tamper/wrong-key/length rejection, and structural CBOR error paths.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    ED25519_PUBLIC_KEY_LEN, ED25519_SIGNATURE_LEN, KNOWN_SUITES, SIGNATURE_DOMAIN_PREFIX,
    SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry, VerifiedEnvelope, known_suite,
    signing_preimage,
};
use proptest::prelude::*;

fn canonical_map(mut entries: Vec<(&str, Value)>) -> Value {
    entries.sort_by(|(a, _), (b, _)| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
    Value::Map(
        entries
            .into_iter()
            .map(|(k, v)| (Value::Text(k.to_owned()), v))
            .collect(),
    )
}

#[derive(Debug, Clone)]
struct EnvelopeFields {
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

fn arb_fields() -> impl Strategy<Value = EnvelopeFields> {
    (
        "[a-z0-9_-]{1,18}",
        prop::option::of("[a-z0-9._-]{1,18}"),
        prop::collection::vec(any::<u8>(), 1..=32),
        prop::collection::vec(any::<u8>(), 1..=32),
        prop::option::of(any::<u64>()),
        prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=16), 0..=3),
        any::<u64>(),
        prop::collection::vec(any::<u8>(), 1..=32),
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
            )| EnvelopeFields {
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

fn build_body_entries(suite_id: u64, fields: &EnvelopeFields) -> Vec<(&'static str, Value)> {
    let mut entries = vec![
        ("suite", Value::UInt(suite_id)),
        ("key_id", Value::Text(fields.key_id.clone())),
        ("event_id", Value::Bytes(fields.event_id.clone())),
        ("object_id", Value::Bytes(fields.object_id.clone())),
        (
            "payload_digest",
            Value::Bytes(fields.payload_digest.clone()),
        ),
        ("payload_len", Value::UInt(fields.payload_len)),
        ("issued_at", Value::UInt(fields.issued_at)),
        ("scope", Value::Text(fields.scope.clone())),
    ];
    if let Some(ref signer_id) = fields.signer_id {
        entries.push(("signer_id", Value::Text(signer_id.clone())));
    }
    if let Some(seq) = fields.sequence {
        entries.push(("sequence", Value::UInt(seq)));
    }
    if !fields.parent_ids.is_empty() {
        entries.push((
            "parent_ids",
            Value::Array(
                fields
                    .parent_ids
                    .iter()
                    .cloned()
                    .map(Value::Bytes)
                    .collect(),
            ),
        ));
    }
    entries
}

fn sign_envelope_with_override(
    suite_id: u64,
    fields: &EnvelopeFields,
    sk: &SigningKey,
    sig_override: Option<Vec<u8>>,
) -> Vec<u8> {
    let mut entries = build_body_entries(suite_id, fields);
    let body_bytes = encode_canonical(&canonical_map(entries.clone())).unwrap();
    let sig = sig_override.unwrap_or_else(|| {
        let preimage = signing_preimage(&body_bytes);
        sk.sign(&preimage).to_bytes().to_vec()
    });
    entries.push(("signature", Value::Bytes(sig)));
    encode_canonical(&canonical_map(entries)).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn signing_preimage_domain_prefix_zero_sep_and_injectivity(
        body_a in prop::collection::vec(any::<u8>(), 0..=128),
        body_b in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        prop_assert_eq!(ED25519_PUBLIC_KEY_LEN, 32);
        prop_assert_eq!(ED25519_SIGNATURE_LEN, 64);
        prop_assert!(!KNOWN_SUITES.is_empty());
        prop_assert!(known_suite(SUITE_ED25519_DET_CBOR_V1).is_some());

        let pre_a = signing_preimage(&body_a);
        let pre_b = signing_preimage(&body_b);

        prop_assert_eq!(pre_a.len(), SIGNATURE_DOMAIN_PREFIX.len() + 1 + body_a.len());
        prop_assert!(pre_a.starts_with(SIGNATURE_DOMAIN_PREFIX));
        prop_assert_eq!(pre_a[SIGNATURE_DOMAIN_PREFIX.len()], 0u8);
        prop_assert_eq!(&pre_a[SIGNATURE_DOMAIN_PREFIX.len() + 1..], body_a.as_slice());
        prop_assert_eq!(pre_a == pre_b, body_a == body_b);
    }

    #[test]
    fn valid_v1_envelope_roundtrip_preserves_all_fields(
        seed in any::<[u8; 32]>(),
        fields in arb_fields(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let pk = sk.verifying_key().to_bytes();

        let env_bytes = sign_envelope_with_override(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            &fields,
            &sk,
            None,
        );

        let reg = SuiteRegistry::v1();
        prop_assert_eq!(reg.len(), 1);
        prop_assert!(!reg.is_empty());
        prop_assert!(reg.allows(SUITE_ED25519_DET_CBOR_V1));
        prop_assert_eq!(reg.allowed(), &[SUITE_ED25519_DET_CBOR_V1]);

        let verified = reg.verify(&env_bytes, &pk).unwrap();
        prop_assert_eq!(
            verified,
            VerifiedEnvelope {
                suite: SUITE_ED25519_DET_CBOR_V1,
                key_id: fields.key_id,
                signer_id: fields.signer_id,
                event_id: fields.event_id,
                object_id: fields.object_id,
                sequence: fields.sequence,
                parent_ids: fields.parent_ids,
                issued_at: fields.issued_at,
                payload_digest: fields.payload_digest,
                payload_len: fields.payload_len,
                scope: fields.scope,
            }
        );
    }

    #[test]
    fn suite_policy_rejects_unknown_and_disallowed_before_crypto(
        seed in any::<[u8; 32]>(),
        fields in arb_fields(),
        unknown_suite in 2u64..=100_000u64,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let pk = sk.verifying_key().to_bytes();
        let bogus_sig = Some(vec![0xAAu8; 5]);

        let v1 = SuiteRegistry::v1();
        let closed = SuiteRegistry::with_allowlist(&[]);
        prop_assert!(closed.is_empty());
        prop_assert_eq!(closed.len(), 0);
        prop_assert!(!closed.allows(SUITE_ED25519_DET_CBOR_V1));

        // Unknown suite fails with UnknownSuite before signature length/crypto checks.
        let unknown_env = sign_envelope_with_override(unknown_suite, &fields, &sk, bogus_sig.clone());
        for reg in [v1, closed] {
            let err = reg.verify(&unknown_env, &pk).unwrap_err();
            prop_assert!(err.is_policy_rejection());
            prop_assert_eq!(err.label(), "unknown_suite");
            prop_assert_eq!(err, SuiteError::UnknownSuite(unknown_suite));
        }

        // Known suite 1 under empty allowlist fails with DisallowedSuite before signature checks.
        let retired_env = sign_envelope_with_override(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            &fields,
            &sk,
            bogus_sig,
        );
        let err_disallowed = closed.verify(&retired_env, &pk).unwrap_err();
        prop_assert!(err_disallowed.is_policy_rejection());
        prop_assert_eq!(err_disallowed.label(), "disallowed_suite");
        prop_assert_eq!(
            err_disallowed,
            SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1)
        );
    }

    #[test]
    fn tampered_signature_wrong_key_and_bad_signature_length_rejected(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        fields in arb_fields(),
        flip_idx in 0usize..ED25519_SIGNATURE_LEN,
        flip_mask in 1u8..=u8::MAX,
        bad_len in (0usize..=128usize).prop_filter("non-64 signature length", |l| *l != ED25519_SIGNATURE_LEN),
    ) {
        prop_assume!(seed_a != seed_b);
        let sk_a = SigningKey::from_bytes(&seed_a);
        let pk_a = sk_a.verifying_key().to_bytes();
        let pk_b = SigningKey::from_bytes(&seed_b).verifying_key().to_bytes();

        let v1 = SuiteRegistry::v1();

        // Wrong verifying key fails with InvalidSignature.
        let valid_env = sign_envelope_with_override(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            &fields,
            &sk_a,
            None,
        );
        let err_wrong_key = v1.verify(&valid_env, &pk_b).unwrap_err();
        prop_assert!(!err_wrong_key.is_policy_rejection());
        prop_assert_eq!(err_wrong_key.label(), "invalid_signature");
        prop_assert_eq!(err_wrong_key, SuiteError::InvalidSignature);

        // Single-bit flip in detached signature fails with InvalidSignature.
        let body_entries = build_body_entries(u64::from(SUITE_ED25519_DET_CBOR_V1), &fields);
        let body_bytes = encode_canonical(&canonical_map(body_entries)).unwrap();
        let mut flipped_sig = sk_a.sign(&signing_preimage(&body_bytes)).to_bytes().to_vec();
        flipped_sig[flip_idx] ^= flip_mask;
        let tampered_env = sign_envelope_with_override(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            &fields,
            &sk_a,
            Some(flipped_sig),
        );
        prop_assert_eq!(v1.verify(&tampered_env, &pk_a), Err(SuiteError::InvalidSignature));

        // Non-64-byte signature fails with BadSignatureLength before dalek parsing.
        let bad_len_env = sign_envelope_with_override(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            &fields,
            &sk_a,
            Some(vec![0x11u8; bad_len]),
        );
        let err_len = v1.verify(&bad_len_env, &pk_a).unwrap_err();
        prop_assert!(!err_len.is_policy_rejection());
        prop_assert_eq!(err_len.label(), "bad_signature_length");
        prop_assert_eq!(err_len, SuiteError::BadSignatureLength(bad_len));
    }

    #[test]
    fn missing_fields_wrong_types_and_trailing_bytes_fail_closed(
        seed in any::<[u8; 32]>(),
        fields in arb_fields(),
        trailing_byte in any::<u8>(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let pk = sk.verifying_key().to_bytes();
        let v1 = SuiteRegistry::v1();

        // Missing detached signature -> MissingSignature.
        let unsigned = encode_canonical(&canonical_map(build_body_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            &fields,
        )))
        .unwrap();
        let err_no_sig = v1.verify(&unsigned, &pk).unwrap_err();
        prop_assert_eq!(err_no_sig.label(), "missing_signature");
        prop_assert_eq!(err_no_sig, SuiteError::MissingSignature);

        // Missing required `key_id` -> MissingField("key_id").
        let mut missing_key_id: Vec<(&str, Value)> = build_body_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            &fields,
        )
        .into_iter()
        .filter(|(k, _)| *k != "key_id")
        .collect();
        missing_key_id.push(("signature", Value::Bytes(vec![0u8; ED25519_SIGNATURE_LEN])));
        let missing_env = encode_canonical(&canonical_map(missing_key_id)).unwrap();
        prop_assert_eq!(
            v1.verify(&missing_env, &pk),
            Err(SuiteError::MissingField("key_id"))
        );

        // Wrong type for `payload_len` (Text instead of UInt) -> WrongType("payload_len").
        let mut bad_type: Vec<(&str, Value)> = build_body_entries(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            &fields,
        )
        .into_iter()
        .map(|(k, v)| {
            if k == "payload_len" {
                (k, Value::Text("not-a-uint".to_owned()))
            } else {
                (k, v)
            }
        })
        .collect();
        bad_type.push(("signature", Value::Bytes(vec![0u8; ED25519_SIGNATURE_LEN])));
        let bad_type_env = encode_canonical(&canonical_map(bad_type)).unwrap();
        prop_assert_eq!(
            v1.verify(&bad_type_env, &pk),
            Err(SuiteError::WrongType("payload_len"))
        );

        // Trailing byte appended to a valid canonical envelope -> Cbor(_).
        let mut trailing_env = sign_envelope_with_override(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            &fields,
            &sk,
            None,
        );
        trailing_env.push(trailing_byte);
        let err_cbor = v1.verify(&trailing_env, &pk).unwrap_err();
        prop_assert!(matches!(err_cbor, SuiteError::Cbor(_)));
        prop_assert_eq!(err_cbor.label(), "cbor");
    }
}
