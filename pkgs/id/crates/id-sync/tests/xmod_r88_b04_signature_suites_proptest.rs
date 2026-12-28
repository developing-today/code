//! Property-based integration tests for `id_sync::federation::slices::b04_signature_suites`
//! (Run 88, Refs #4406, #10207).
//!
//! Covers:
//! - Valid Ed25519 + deterministic-CBOR envelope round-trip verification and field fidelity.
//! - Bit-flip signature tampering, wrong verifying key, and fail-closed allowlist policy
//!   rejection (`DisallowedSuite`, `UnknownSuite`).
//! - Typed error handling for missing required fields, wrong field types, missing detached
//!   signature, and bad signature lengths.
//! - `signing_preimage` domain separation and `known_suite` lookup invariants.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    ED25519_SIGNATURE_LEN, KNOWN_SUITES, SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519_DET_CBOR_V1,
    SuiteError, SuiteRegistry, known_suite, signing_preimage,
};
use proptest::prelude::*;

fn canonical_map(mut entries: Vec<(&str, Value)>) -> Value {
    // RFC 8949 deterministic CBOR map key order for text keys: shorter length first,
    // then lexicographical UTF-8 byte order.
    entries.sort_by(|(a, _), (b, _)| {
        a.len()
            .cmp(&b.len())
            .then_with(|| a.as_bytes().cmp(b.as_bytes()))
    });
    Value::Map(
        entries
            .into_iter()
            .map(|(k, v)| (Value::Text(k.to_owned()), v))
            .collect(),
    )
}

#[derive(Debug, Clone)]
struct EnvelopeInputs {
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
        "[a-z0-9_-]{1,16}",
        prop::option::of("[a-z0-9_-]{1,16}"),
        prop::collection::vec(any::<u8>(), 1..33),
        prop::collection::vec(any::<u8>(), 1..33),
        prop::option::of(any::<u64>()),
        prop::collection::vec(prop::collection::vec(any::<u8>(), 1..17), 0..4),
        any::<u64>(),
        prop::collection::vec(any::<u8>(), 1..33),
        any::<u64>(),
        "[a-z0-9:/._-]{1,24}",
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

fn body_entries(inp: &EnvelopeInputs, suite_val: Value) -> Vec<(&'static str, Value)> {
    let mut entries = vec![
        ("suite", suite_val),
        ("key_id", Value::Text(inp.key_id.clone())),
        ("event_id", Value::Bytes(inp.event_id.clone())),
        ("object_id", Value::Bytes(inp.object_id.clone())),
        ("payload_digest", Value::Bytes(inp.payload_digest.clone())),
        ("payload_len", Value::UInt(inp.payload_len)),
        ("issued_at", Value::UInt(inp.issued_at)),
        ("scope", Value::Text(inp.scope.clone())),
    ];
    if let Some(ref signer_id) = inp.signer_id {
        entries.push(("signer_id", Value::Text(signer_id.clone())));
    }
    if let Some(seq) = inp.sequence {
        entries.push(("sequence", Value::UInt(seq)));
    }
    if !inp.parent_ids.is_empty() {
        entries.push((
            "parent_ids",
            Value::Array(inp.parent_ids.iter().cloned().map(Value::Bytes).collect()),
        ));
    }
    entries
}

fn sign_envelope(
    entries: Vec<(&'static str, Value)>,
    key: &SigningKey,
) -> Result<Vec<u8>, id_core::canonical_cbor::CborError> {
    let body_bytes = encode_canonical(&canonical_map(entries.clone()))?;
    let preimage = signing_preimage(&body_bytes);
    let sig = key.sign(&preimage).to_bytes().to_vec();
    let mut full = entries;
    full.push(("signature", Value::Bytes(sig)));
    encode_canonical(&canonical_map(full))
}

proptest! {
    #[test]
    fn valid_envelope_verifies_and_rejects_tampering_or_disallowed_policy(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        inp in envelope_inputs_strategy(),
        sig_flip_idx in 0usize..ED25519_SIGNATURE_LEN,
    ) {
        prop_assume!(key_seed != other_seed);
        let key = SigningKey::from_bytes(&key_seed);
        let other = SigningKey::from_bytes(&other_seed);
        let pk = key.verifying_key().to_bytes();
        let other_pk = other.verifying_key().to_bytes();

        let entries = body_entries(&inp, Value::UInt(u64::from(SUITE_ED25519_DET_CBOR_V1)));
        let Ok(envelope_bytes) = sign_envelope(entries.clone(), &key) else {
            return Err(TestCaseError::fail("canonical envelope encoding must succeed"));
        };

        let v1 = SuiteRegistry::v1();
        let Ok(verified) = v1.verify(&envelope_bytes, &pk) else {
            return Err(TestCaseError::fail("valid signed envelope must verify"));
        };
        prop_assert_eq!(verified.suite, SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(verified.key_id, inp.key_id);
        prop_assert_eq!(verified.signer_id, inp.signer_id);
        prop_assert_eq!(verified.event_id, inp.event_id);
        prop_assert_eq!(verified.object_id, inp.object_id);
        prop_assert_eq!(verified.sequence, inp.sequence);
        prop_assert_eq!(verified.parent_ids, inp.parent_ids);
        prop_assert_eq!(verified.issued_at, inp.issued_at);
        prop_assert_eq!(verified.payload_digest, inp.payload_digest);
        prop_assert_eq!(verified.payload_len, inp.payload_len);
        prop_assert_eq!(verified.scope, inp.scope);

        // Wrong verifying key fails with InvalidSignature.
        prop_assert_eq!(
            v1.verify(&envelope_bytes, &other_pk),
            Err(SuiteError::InvalidSignature)
        );

        // Fail-closed allowlist rejects even a validly signed v1 envelope before crypto.
        let retired = SuiteRegistry::with_allowlist(&[]);
        let retired_err = retired.verify(&envelope_bytes, &pk);
        prop_assert_eq!(
            &retired_err,
            &Err(SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1))
        );
        if let Err(err) = retired_err {
            prop_assert!(err.is_policy_rejection());
        }

        // Flipping a single bit in the detached signature rejects with InvalidSignature.
        let Ok(body_bytes) = encode_canonical(&canonical_map(entries.clone())) else {
            return Err(TestCaseError::fail("canonical body encoding must succeed"));
        };
        let mut bad_sig = key.sign(&signing_preimage(&body_bytes)).to_bytes();
        bad_sig[sig_flip_idx] ^= 1;
        let mut tampered = entries;
        tampered.push(("signature", Value::Bytes(bad_sig.to_vec())));
        let Ok(tampered_bytes) = encode_canonical(&canonical_map(tampered)) else {
            return Err(TestCaseError::fail("tampered envelope encoding must succeed"));
        };
        prop_assert_eq!(
            v1.verify(&tampered_bytes, &pk),
            Err(SuiteError::InvalidSignature)
        );
    }

    #[test]
    fn unknown_suite_and_bad_signature_length_fail_closed(
        key_seed in any::<[u8; 32]>(),
        inp in envelope_inputs_strategy(),
        unknown_id in any::<u64>().prop_filter("must not be v1", |&id| id != u64::from(SUITE_ED25519_DET_CBOR_V1)),
        bad_sig_len in (0usize..=128).prop_filter("must not be 64", |&n| n != ED25519_SIGNATURE_LEN),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let pk = key.verifying_key().to_bytes();
        let v1 = SuiteRegistry::v1();

        // Unknown suite fails closed before any signature check.
        let mut unknown_entries = body_entries(&inp, Value::UInt(unknown_id));
        unknown_entries.push(("signature", Value::Bytes(vec![0u8; ED25519_SIGNATURE_LEN])));
        let Ok(unknown_bytes) = encode_canonical(&canonical_map(unknown_entries)) else {
            return Err(TestCaseError::fail("unknown-suite envelope encoding must succeed"));
        };
        let res = v1.verify(&unknown_bytes, &pk);
        prop_assert_eq!(res.clone(), Err(SuiteError::UnknownSuite(unknown_id)));
        if let Err(err) = res {
            prop_assert!(err.is_policy_rejection());
        }

        // Bad signature length returns BadSignatureLength.
        let mut bad_len_entries = body_entries(&inp, Value::UInt(u64::from(SUITE_ED25519_DET_CBOR_V1)));
        bad_len_entries.push(("signature", Value::Bytes(vec![7u8; bad_sig_len])));
        let Ok(bad_len_bytes) = encode_canonical(&canonical_map(bad_len_entries)) else {
            return Err(TestCaseError::fail("bad-sig-len envelope encoding must succeed"));
        };
        prop_assert_eq!(
            v1.verify(&bad_len_bytes, &pk),
            Err(SuiteError::BadSignatureLength(bad_sig_len))
        );
    }

    #[test]
    fn signing_preimage_and_known_suite_invariants(
        body in prop::collection::vec(any::<u8>(), 0..128),
        suite_id in any::<u16>(),
    ) {
        let preimage = signing_preimage(&body);
        prop_assert_eq!(preimage.len(), SIGNATURE_DOMAIN_PREFIX.len() + 1 + body.len());
        prop_assert_eq!(&preimage[..SIGNATURE_DOMAIN_PREFIX.len()], SIGNATURE_DOMAIN_PREFIX);
        prop_assert_eq!(preimage[SIGNATURE_DOMAIN_PREFIX.len()], 0);
        prop_assert_eq!(&preimage[SIGNATURE_DOMAIN_PREFIX.len() + 1..], body.as_slice());

        if suite_id == SUITE_ED25519_DET_CBOR_V1 {
            prop_assert!(known_suite(suite_id).is_some());
        } else {
            prop_assert_eq!(known_suite(suite_id), None);
        }
    }
}

#[test]
fn missing_required_fields_and_wrong_types_return_typed_errors() {
    let key = SigningKey::from_bytes(&[3u8; 32]);
    let pk = key.verifying_key().to_bytes();
    let v1 = SuiteRegistry::v1();
    assert_eq!(KNOWN_SUITES.len(), 1);

    let base_inp = EnvelopeInputs {
        key_id: "k1".to_owned(),
        signer_id: None,
        event_id: vec![1, 2],
        object_id: vec![3, 4],
        sequence: None,
        parent_ids: Vec::new(),
        issued_at: 42,
        payload_digest: vec![5, 6],
        payload_len: 10,
        scope: "world/test".to_owned(),
    };

    // Missing detached signature.
    let no_sig_bytes = encode_canonical(&canonical_map(body_entries(
        &base_inp,
        Value::UInt(u64::from(SUITE_ED25519_DET_CBOR_V1)),
    )))
    .unwrap();
    assert_eq!(
        v1.verify(&no_sig_bytes, &pk),
        Err(SuiteError::MissingSignature)
    );

    // Coerced text "1" for suite must fail with WrongType("suite").
    let mut text_suite = body_entries(&base_inp, Value::Text("1".to_owned()));
    text_suite.push(("signature", Value::Bytes(vec![0u8; ED25519_SIGNATURE_LEN])));
    let text_suite_bytes = encode_canonical(&canonical_map(text_suite)).unwrap();
    assert_eq!(
        v1.verify(&text_suite_bytes, &pk),
        Err(SuiteError::WrongType("suite"))
    );

    // Dropping each required field yields MissingField(name).
    for drop_field in [
        "suite",
        "key_id",
        "event_id",
        "object_id",
        "payload_digest",
        "payload_len",
        "issued_at",
        "scope",
    ] {
        let mut entries: Vec<(&'static str, Value)> =
            body_entries(&base_inp, Value::UInt(u64::from(SUITE_ED25519_DET_CBOR_V1)))
                .into_iter()
                .filter(|(k, _)| *k != drop_field)
                .collect();
        entries.push(("signature", Value::Bytes(vec![0u8; ED25519_SIGNATURE_LEN])));
        let bytes = encode_canonical(&canonical_map(entries)).unwrap();
        assert_eq!(
            v1.verify(&bytes, &pk),
            Err(SuiteError::MissingField(drop_field))
        );
    }
}
