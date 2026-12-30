//! Offline-replay verification threat-model tests for `id_core::signed_envelope`.
//!
//! Covers canonical CBOR round-trips, unknown-critical-field and non-canonical
//! byte rejection, domain-separated signature preimages, payload-length and
//! digest tamper detection, predecessor-chain identity separation, weak/bad
//! Ed25519 key rejection, and unsupported version/suite fail-closed errors.
//!
//! Refs #10226, Refs #9114.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{CborError, Value, encode_canonical};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile, IdShapeError};
use id_core::signed_envelope::{
    BODY_VERSION, Body, Envelope, EnvelopeError, LogicalGraphId, MAX_LABEL_BYTES, PayloadId,
    SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519, signature_preimage,
};

fn sample_body(key: &SigningKey, payload: &[u8]) -> Body {
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, payload).expect("payload id");
    Body {
        domain: "id.assertion".to_owned(),
        context: "tenant-alpha".to_owned(),
        subject: Some(*payload_id.content_id()),
        graph: Some(LogicalGraphId::new([0x2A; DIGEST_BYTES])),
        predecessor: None,
        signer_id: "node-alpha".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id,
        payload_length: payload.len() as u64,
    }
}

#[test]
fn signed_envelope_round_trip_predecessor_chain_and_identity_separation() {
    let key = SigningKey::from_bytes(&[11u8; 32]);
    let payload1 = b"first assertion payload".to_vec();
    let body1 = sample_body(&key, &payload1);
    let env1 = Envelope::sign(body1, payload1, &key).expect("sign env1");

    let bytes1 = env1.canonical_bytes().expect("canonical bytes1");
    let decoded1 = Envelope::decode(&bytes1).expect("decode env1");
    decoded1
        .verify(&ProfileDispatch::default())
        .expect("verify env1");
    let id1 = decoded1.id(HashProfile::RawBlake3_256).expect("id1");

    // Preimage starts with SIGNATURE_DOMAIN_PREFIX and length-framed domain.
    let preimage1 = env1.signature_preimage_bytes().expect("preimage1");
    assert_eq!(preimage1, signature_preimage(&env1.body).expect("preimage"));
    assert!(preimage1.starts_with(SIGNATURE_DOMAIN_PREFIX));

    // Second envelope chains via predecessor = Some(id1); distinct EnvelopeId even with same payload.
    let payload2 = b"first assertion payload".to_vec();
    let mut body2 = sample_body(&key, &payload2);
    body2.predecessor = Some(id1);
    let env2 = Envelope::sign(body2, payload2, &key).expect("sign env2");
    env2.verify(&ProfileDispatch::default())
        .expect("verify env2");
    assert!(env2.body.has_predecessor());
    let id2 = env2.id(HashProfile::RawBlake3_256).expect("id2");
    assert_ne!(id1, id2);
    assert_eq!(env1.payload_id(), env2.payload_id());

    // Mutating the signature changes EnvelopeId while PayloadId stays identical.
    let mut altered_sig = env1.clone();
    altered_sig.signature[0] ^= 0x01;
    let id1_altered = altered_sig
        .id(HashProfile::RawBlake3_256)
        .expect("altered id");
    assert_ne!(id1, id1_altered);
    assert_eq!(altered_sig.payload_id(), env1.payload_id());
    assert_eq!(
        altered_sig
            .verify(&ProfileDispatch::default())
            .expect_err("tampered signature must fail"),
        EnvelopeError::BadSignature
    );
}

#[test]
fn tamper_on_domain_context_payload_or_length_fails_closed() {
    let key = SigningKey::from_bytes(&[22u8; 32]);
    let payload = b"immutable record bytes".to_vec();
    let env = Envelope::sign(sample_body(&key, &payload), payload, &key).expect("sign");
    let dispatch = ProfileDispatch::default();

    // Cross-domain replay: mutating body.domain invalidates Ed25519 signature.
    let mut wrong_domain = env.clone();
    wrong_domain.body.domain = "id.other-domain".to_owned();
    let err = wrong_domain
        .verify(&dispatch)
        .expect_err("cross-domain replay must fail");
    assert_eq!(err, EnvelopeError::BadSignature);
    assert_eq!(err.class(), "bad_signature");

    // Cross-context replay: mutating body.context invalidates signature.
    let mut wrong_context = env.clone();
    wrong_context.body.context = "tenant-beta".to_owned();
    assert_eq!(
        wrong_context
            .verify(&dispatch)
            .expect_err("cross-context replay must fail"),
        EnvelopeError::BadSignature
    );

    // Payload byte flip with same length fails with DigestMismatch before signature check.
    let mut flipped_payload = env.clone();
    flipped_payload.payload[0] ^= 0x80;
    let err = flipped_payload
        .verify(&dispatch)
        .expect_err("payload byte flip must fail");
    assert_eq!(err, EnvelopeError::Id(IdShapeError::DigestMismatch));
    assert_eq!(err.class(), "digest_mismatch");
    assert!(err.is_payload_error());

    // Payload truncation fails with PayloadLength.
    let mut short_payload = env.clone();
    short_payload.payload.pop();
    let err = short_payload
        .verify(&dispatch)
        .expect_err("truncated payload must fail");
    assert!(matches!(err, EnvelopeError::PayloadLength { .. }));
    assert_eq!(err.class(), "payload_length");
    assert!(err.is_payload_error());
}

#[test]
fn sign_and_verify_reject_key_mismatch_weak_key_and_unsupported_suite() {
    let key_a = SigningKey::from_bytes(&[33u8; 32]);
    let key_b = SigningKey::from_bytes(&[44u8; 32]);
    let payload = b"auth check".to_vec();

    // Signing with mismatched key fails with KeyMismatch.
    let body_a = sample_body(&key_a, &payload);
    let err = Envelope::sign(body_a, payload.clone(), &key_b)
        .expect_err("mismatched signing key must fail");
    assert_eq!(err, EnvelopeError::KeyMismatch);
    assert_eq!(err.class(), "bad_key");

    // Unsupported suite fails at sign and verify_metadata_and_payload.
    let mut bad_suite = sample_body(&key_a, &payload);
    bad_suite.suite = "rsa-pkcs1".to_owned();
    let err = Envelope::sign(bad_suite, payload.clone(), &key_a)
        .expect_err("unsupported suite must fail");
    assert_eq!(err, EnvelopeError::UnsupportedSuite("rsa-pkcs1".to_owned()));
    assert_eq!(err.class(), "unsupported");

    // Small-order / identity Ed25519 public key (all-zero or [1, 0, ...]) fails with BadKey.
    let mut env = Envelope::sign(sample_body(&key_a, &payload), payload, &key_a).expect("sign");
    let mut small_order_key = [0u8; 32];
    small_order_key[0] = 1;
    env.body.key = small_order_key;
    let err = env
        .verify(&ProfileDispatch::default())
        .expect_err("small-order public key must fail with BadKey");
    assert_eq!(err, EnvelopeError::BadKey);
    assert_eq!(err.class(), "bad_key");
}

#[test]
fn decode_rejects_unknown_critical_fields_trailing_bytes_bad_version_and_empty_labels() {
    let key = SigningKey::from_bytes(&[55u8; 32]);
    let payload = b"cbor strictness".to_vec();
    let env = Envelope::sign(sample_body(&key, &payload), payload.clone(), &key).expect("sign");
    let canonical = env.canonical_bytes().expect("canonical");

    // Trailing byte after canonical CBOR fails closed.
    let mut with_trailing = canonical.clone();
    with_trailing.push(0x00);
    assert!(matches!(
        Envelope::decode(&with_trailing),
        Err(EnvelopeError::Cbor(_))
    ));

    // Unknown critical field at envelope top level fails with UnknownCriticalField.
    let Value::Map(mut entries) = env.to_value().expect("to_value") else {
        unreachable!("envelope encodes as a CBOR map");
    };
    entries.push((Value::Text("smuggled".to_owned()), Value::UInt(1)));
    let bad_cbor = encode_canonical(&Value::Map(entries)).expect("encode map");
    let err = Envelope::decode(&bad_cbor).expect_err("unknown critical field must fail");
    assert!(matches!(
        err,
        EnvelopeError::Cbor(CborError::UnknownCriticalField { ref field }) if field == "smuggled"
    ));

    // Unsupported body version fails with UnsupportedVersion.
    let Value::Map(mut body_entries) = env.body.to_value().expect("body value") else {
        unreachable!("body encodes as a CBOR map");
    };
    for (k, v) in &mut body_entries {
        if matches!(k, Value::Text(s) if s == "v") {
            *v = Value::UInt(BODY_VERSION + 1);
        }
    }
    let bad_ver_err = Body::from_value(&Value::Map(body_entries))
        .expect_err("unsupported body version must fail");
    assert_eq!(
        bad_ver_err,
        EnvelopeError::UnsupportedVersion(BODY_VERSION + 1)
    );

    // Empty and over-length labels fail closed.
    let mut empty_domain = sample_body(&key, &payload);
    empty_domain.domain.clear();
    assert!(matches!(
        empty_domain.to_value(),
        Err(EnvelopeError::Field {
            field: "domain",
            ..
        })
    ));

    let mut long_signer = sample_body(&key, &payload);
    long_signer.signer_id = "x".repeat(MAX_LABEL_BYTES + 1);
    assert!(matches!(
        long_signer.to_value(),
        Err(EnvelopeError::Field {
            field: "signer_id",
            ..
        })
    ));

    // PayloadId::from_content_id round-trips cleanly with ContentId.
    let cid = ContentId::of_bytes(HashProfile::RawBlake3_256, &payload).expect("cid");
    assert_eq!(PayloadId::from_content_id(cid).content_id(), &cid);
}
