//! Property-based tests for [`id_sync::federation::slices::b04_signature_suites`].
//!
//! Covers [`signing_preimage`] domain separation, [`SuiteRegistry`] allowlist
//! fail-closed policy, valid Ed25519 deterministic-CBOR envelope verification,
//! unknown/disallowed suite rejection, bad signature length, and signature
//! bit-flip refusal.

use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    ED25519_SIGNATURE_LEN, SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519_DET_CBOR_V1, SuiteError,
    SuiteRegistry, known_suite, signing_preimage,
};
use proptest::prelude::*;

fn ascii_ident_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(b'a'..=b'z', 1..=16)
        .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
}

#[derive(Debug)]
struct EnvelopeFields<'a> {
    suite: u64,
    key_id: &'a str,
    scope: &'a str,
    event_id: &'a [u8],
    object_id: &'a [u8],
    payload_digest: &'a [u8],
    payload_len: u64,
    issued_at: u64,
    signer_id: Option<&'a str>,
    sequence: Option<u64>,
}

fn build_body_entries(fields: &EnvelopeFields<'_>) -> Vec<(Value, Value)> {
    let mut entries = vec![
        (Value::Text("suite".to_owned()), Value::UInt(fields.suite)),
        (
            Value::Text("key_id".to_owned()),
            Value::Text(fields.key_id.to_owned()),
        ),
        (
            Value::Text("event_id".to_owned()),
            Value::Bytes(fields.event_id.to_vec()),
        ),
        (
            Value::Text("object_id".to_owned()),
            Value::Bytes(fields.object_id.to_vec()),
        ),
        (
            Value::Text("payload_digest".to_owned()),
            Value::Bytes(fields.payload_digest.to_vec()),
        ),
        (
            Value::Text("payload_len".to_owned()),
            Value::UInt(fields.payload_len),
        ),
        (
            Value::Text("issued_at".to_owned()),
            Value::UInt(fields.issued_at),
        ),
        (
            Value::Text("scope".to_owned()),
            Value::Text(fields.scope.to_owned()),
        ),
    ];
    if let Some(sid) = fields.signer_id {
        entries.push((
            Value::Text("signer_id".to_owned()),
            Value::Text(sid.to_owned()),
        ));
    }
    if let Some(seq) = fields.sequence {
        entries.push((Value::Text("sequence".to_owned()), Value::UInt(seq)));
    }
    entries
}

proptest! {
    #[test]
    fn signing_preimage_prepends_domain_and_zero_separator(
        body in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let preimage = signing_preimage(&body);
        prop_assert_eq!(preimage.len(), SIGNATURE_DOMAIN_PREFIX.len() + 1 + body.len());
        prop_assert!(preimage.starts_with(SIGNATURE_DOMAIN_PREFIX));
        prop_assert_eq!(preimage.get(SIGNATURE_DOMAIN_PREFIX.len()), Some(&0u8));
        prop_assert!(preimage.ends_with(&body));
    }

    #[test]
    fn valid_v1_envelope_verifies_and_rejects_disallowed_bad_len_or_tampered_sig(
        seed in any::<[u8; 32]>(),
        key_id in ascii_ident_strategy(),
        scope in ascii_ident_strategy(),
        event_id in prop::collection::vec(any::<u8>(), 1..=32),
        object_id in prop::collection::vec(any::<u8>(), 1..=32),
        payload_digest in prop::collection::vec(any::<u8>(), 1..=32),
        payload_len in any::<u64>(),
        issued_at in any::<u64>(),
        signer_id in prop::option::of(ascii_ident_strategy()),
        sequence in prop::option::of(any::<u64>()),
        bad_sig_len in 0usize..64usize,
        flip_index in 0usize..ED25519_SIGNATURE_LEN,
    ) {
        let signing_key = SigningKey::from_bytes(&seed);
        let vk = signing_key.verifying_key().to_bytes();

        let body_entries = build_body_entries(&EnvelopeFields {
            suite: u64::from(SUITE_ED25519_DET_CBOR_V1),
            key_id: &key_id,
            scope: &scope,
            event_id: &event_id,
            object_id: &object_id,
            payload_digest: &payload_digest,
            payload_len,
            issued_at,
            signer_id: signer_id.as_deref(),
            sequence,
        });
        let Ok(body_bytes) = encode_canonical(&Value::Map(body_entries.clone())) else {
            return Err(TestCaseError::fail("canonical body encoding must succeed"));
        };
        let preimage = signing_preimage(&body_bytes);
        let sig = signing_key.sign(&preimage).to_bytes();

        let mut env_entries = body_entries.clone();
        env_entries.push((Value::Text("signature".to_owned()), Value::Bytes(sig.to_vec())));
        let Ok(env_bytes) = encode_canonical(&Value::Map(env_entries)) else {
            return Err(TestCaseError::fail("canonical envelope encoding must succeed"));
        };

        let Ok(verified) = SuiteRegistry::v1().verify(&env_bytes, &vk) else {
            return Err(TestCaseError::fail("valid v1 envelope must verify"));
        };
        prop_assert_eq!(verified.suite, SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(verified.key_id, key_id);
        prop_assert_eq!(verified.signer_id, signer_id);
        prop_assert_eq!(verified.event_id, event_id);
        prop_assert_eq!(verified.object_id, object_id);
        prop_assert_eq!(verified.sequence, sequence);
        prop_assert!(verified.parent_ids.is_empty());
        prop_assert_eq!(verified.issued_at, issued_at);
        prop_assert_eq!(verified.payload_digest, payload_digest);
        prop_assert_eq!(verified.payload_len, payload_len);
        prop_assert_eq!(verified.scope, scope);

        // Fail-closed allowlist rejects known suite without falling back.
        let disallowed = SuiteRegistry::with_allowlist(&[]).verify(&env_bytes, &vk);
        prop_assert_eq!(
            disallowed.as_ref().err(),
            Some(&SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1))
        );
        if let Err(err) = disallowed {
            prop_assert!(err.is_policy_rejection());
            prop_assert_eq!(err.label(), "disallowed_suite");
        }

        // Wrong signature length produces BadSignatureLength.
        let mut short_entries = body_entries.clone();
        short_entries.push((
            Value::Text("signature".to_owned()),
            Value::Bytes(vec![0u8; bad_sig_len]),
        ));
        let Ok(short_bytes) = encode_canonical(&Value::Map(short_entries)) else {
            return Err(TestCaseError::fail("short-sig envelope encoding must succeed"));
        };
        prop_assert_eq!(
            SuiteRegistry::v1().verify(&short_bytes, &vk),
            Err(SuiteError::BadSignatureLength(bad_sig_len))
        );

        // Flipping a bit in the signature fails verification.
        let mut bad_sig = sig;
        if let Some(byte) = bad_sig.get_mut(flip_index) {
            *byte ^= 0x01;
        }
        let mut bad_entries = body_entries;
        bad_entries.push((
            Value::Text("signature".to_owned()),
            Value::Bytes(bad_sig.to_vec()),
        ));
        let Ok(bad_bytes) = encode_canonical(&Value::Map(bad_entries)) else {
            return Err(TestCaseError::fail("bad-sig envelope encoding must succeed"));
        };
        prop_assert_eq!(
            SuiteRegistry::v1().verify(&bad_bytes, &vk),
            Err(SuiteError::InvalidSignature)
        );
    }

    #[test]
    fn unknown_suite_id_fails_closed_before_signature_work(
        suite_id in any::<u64>(),
        vk in any::<[u8; 32]>(),
    ) {
        prop_assume!(suite_id != u64::from(SUITE_ED25519_DET_CBOR_V1));
        let mut entries = build_body_entries(&EnvelopeFields {
            suite: suite_id,
            key_id: "k1",
            scope: "world",
            event_id: b"ev",
            object_id: b"obj",
            payload_digest: b"dig",
            payload_len: 0,
            issued_at: 1,
            signer_id: None,
            sequence: None,
        });
        entries.push((Value::Text("signature".to_owned()), Value::Bytes(Vec::new())));
        let Ok(env_bytes) = encode_canonical(&Value::Map(entries)) else {
            return Err(TestCaseError::fail("unknown-suite envelope encoding must succeed"));
        };
        let err = SuiteRegistry::v1().verify(&env_bytes, &vk);
        prop_assert_eq!(err.as_ref().err(), Some(&SuiteError::UnknownSuite(suite_id)));
        if let Err(e) = err {
            prop_assert!(e.is_policy_rejection());
            prop_assert_eq!(e.label(), "unknown_suite");
        }
    }

    #[test]
    fn known_suite_only_recognizes_v1_id(id in any::<u16>()) {
        if id == SUITE_ED25519_DET_CBOR_V1 {
            prop_assert!(known_suite(id).is_some());
        } else {
            prop_assert!(known_suite(id).is_none());
        }
    }
}

#[test]
fn registry_v1_and_empty_metadata_invariants() {
    let v1 = SuiteRegistry::v1();
    assert_eq!(v1.len(), 1);
    assert!(!v1.is_empty());
    assert!(v1.allows(SUITE_ED25519_DET_CBOR_V1));
    assert_eq!(v1.allowed(), &[SUITE_ED25519_DET_CBOR_V1]);

    let empty = SuiteRegistry::with_allowlist(&[]);
    assert_eq!(empty.len(), 0);
    assert!(empty.is_empty());
    assert!(!empty.allows(SUITE_ED25519_DET_CBOR_V1));
}
