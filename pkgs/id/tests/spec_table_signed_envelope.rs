//! Spec-derived test table: Signed Envelope Identity Separation (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/signed_envelope.rs` (#10226).
//!
//! - `PayloadId`, `Body`, `signature_preimage`, and `EnvelopeId` hash distinct,
//!   non-recursive byte sequences.
//! - `Body` validates non-empty, bounded (`<= MAX_LABEL_BYTES`) labels for
//!   `domain`, `context`, and `signer_id`, and round-trips through canonical
//!   CBOR (`to_value` / `from_value` / `canonical_bytes`).
//! - `signature_preimage` frames `SIGNATURE_DOMAIN_PREFIX || u32_be(len(domain))
//!   || domain || canonical_cbor(body)`.
//! - `Envelope::sign`, `Envelope::decode`, `Envelope::id`,
//!   `Envelope::verify_metadata_and_payload`, and `Envelope::verify` enforce
//!   key matching, suite checking, payload length/digest checks, profile
//!   dispatch policy, and strict Ed25519 verification.
//! - `EnvelopeError::class`, `is_signature_or_key_error`, and
//!   `is_payload_error` classify every failure deterministically.
//!
//! Coverage statement: covers constants (`SIGNATURE_DOMAIN_PREFIX`,
//! `SUITE_ED25519`, `BODY_VERSION`, `MAX_LABEL_BYTES`), `PayloadId`,
//! `EnvelopeId`, `LogicalGraphId`, `Body`, `signature_preimage`, `Envelope`,
//! and `EnvelopeError`. Does not cover journal batch verification or storage.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::hash_profile::{DEFAULT_MAX_CONTENT_BYTES, ProfileDispatch};
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile, IdShapeError, ParsePolicy};
use id_core::signed_envelope::{
    BODY_VERSION, Body, Envelope, EnvelopeError, EnvelopeId, LogicalGraphId, MAX_LABEL_BYTES,
    PayloadId, SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519, signature_preimage,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sample_body(key: &SigningKey, payload: &[u8]) -> Body {
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, payload).unwrap();
    Body {
        domain: "id.assertion".to_owned(),
        context: "tenant-alpha".to_owned(),
        subject: Some(*payload_id.content_id()),
        graph: Some(LogicalGraphId::new([0x42; DIGEST_BYTES])),
        predecessor: Some(EnvelopeId::from_content_id(
            ContentId::of_bytes(HashProfile::RawBlake3_256, b"prev").unwrap(),
        )),
        signer_id: "signer-1".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id,
        payload_length: payload.len() as u64,
    }
}

#[test]
fn body_accessors_canonical_cbor_and_label_bounds() {
    assert_eq!(BODY_VERSION, 1);
    assert_eq!(SUITE_ED25519, "ed25519");
    assert_eq!(MAX_LABEL_BYTES, 256);

    let key = signing_key(7);
    let payload = b"hello signed envelope";
    let body = sample_body(&key, payload);

    assert!(body.has_subject());
    assert!(body.has_graph());
    assert!(body.has_predecessor());
    assert!(body.is_ed25519());
    assert_eq!(body.payload_id.profile(), HashProfile::RawBlake3_256);
    assert_eq!(body.payload_id.digest().len(), DIGEST_BYTES);

    let value = body.to_value().unwrap();
    let decoded = Body::from_value(&value).unwrap();
    assert_eq!(decoded, body);
    assert_eq!(
        body.canonical_bytes().unwrap(),
        decoded.canonical_bytes().unwrap()
    );

    // Optional references omitted cleanly.
    let mut minimal = body.clone();
    minimal.subject = None;
    minimal.graph = None;
    minimal.predecessor = None;
    assert!(!minimal.has_subject());
    assert!(!minimal.has_graph());
    assert!(!minimal.has_predecessor());
    assert_eq!(
        Body::from_value(&minimal.to_value().unwrap()).unwrap(),
        minimal
    );

    // Empty and over-limit labels are rejected with EnvelopeError::Field.
    let too_long = "x".repeat(MAX_LABEL_BYTES + 1);
    for (field_name, mutate) in [
        (
            "domain",
            (|b: &mut Body, s: String| b.domain = s) as fn(&mut Body, String),
        ),
        ("context", |b: &mut Body, s: String| b.context = s),
        ("signer_id", |b: &mut Body, s: String| b.signer_id = s),
    ] {
        let mut empty_body = body.clone();
        mutate(&mut empty_body, String::new());
        let err_empty = empty_body.to_value().unwrap_err();
        assert_eq!(
            err_empty,
            EnvelopeError::Field {
                field: field_name,
                problem: "must not be empty",
            }
        );
        assert_eq!(err_empty.class(), "malformed");

        let mut long_body = body.clone();
        mutate(&mut long_body, too_long.clone());
        let err_long = long_body.to_value().unwrap_err();
        assert_eq!(
            err_long,
            EnvelopeError::Field {
                field: field_name,
                problem: "is too long",
            }
        );
        assert_eq!(err_long.class(), "malformed");
    }
}

#[test]
fn signature_preimage_framing_matches_spec() {
    let key = signing_key(9);
    let body = sample_body(&key, b"payload-bytes");
    let canonical = body.canonical_bytes().unwrap();
    let preimage = signature_preimage(&body).unwrap();

    let mut expected = Vec::new();
    expected.extend_from_slice(SIGNATURE_DOMAIN_PREFIX);
    expected.extend_from_slice(&(u32::try_from(body.domain.len()).unwrap()).to_be_bytes());
    expected.extend_from_slice(body.domain.as_bytes());
    expected.extend_from_slice(&canonical);

    assert_eq!(preimage, expected);
}

#[test]
fn envelope_sign_decode_id_and_verify_round_trip() {
    let key = signing_key(15);
    let payload = b"canonical envelope payload".to_vec();
    let body = sample_body(&key, &payload);
    let env = Envelope::sign(body.clone(), payload.clone(), &key).unwrap();

    assert_eq!(env.domain(), "id.assertion");
    assert_eq!(env.context(), "tenant-alpha");
    assert_eq!(env.signer_id(), "signer-1");
    assert_eq!(env.payload_id(), body.payload_id);
    assert_eq!(env.payload_len(), payload.len());
    assert_eq!(
        env.signature_preimage_bytes().unwrap(),
        signature_preimage(&body).unwrap()
    );

    let encoded = env.canonical_bytes().unwrap();
    let decoded = Envelope::decode(&encoded).unwrap();
    assert_eq!(decoded, env);

    let dispatch = ProfileDispatch::default();
    decoded.verify_metadata_and_payload(&dispatch).unwrap();
    decoded.verify(&dispatch).unwrap();

    // Mutating the signature changes EnvelopeId while PayloadId stays unchanged.
    let id_before = decoded.id(HashProfile::RawBlake3_256).unwrap();
    let mut tampered = decoded.clone();
    tampered.signature[0] ^= 0x01;
    let id_after = tampered.id(HashProfile::RawBlake3_256).unwrap();
    assert_ne!(id_before, id_after);
    assert_eq!(tampered.payload_id(), decoded.payload_id());

    let sig_err = tampered.verify(&dispatch).unwrap_err();
    assert_eq!(sig_err, EnvelopeError::BadSignature);
    assert_eq!(sig_err.class(), "bad_signature");
    assert!(sig_err.is_signature_or_key_error());
    assert!(!sig_err.is_payload_error());
}

#[test]
fn envelope_rejection_table_and_error_classes() {
    let key = signing_key(21);
    let other_key = signing_key(22);
    let payload = b"authentic bytes".to_vec();
    let body = sample_body(&key, &payload);
    let dispatch = ProfileDispatch::default();

    // KeyMismatch at sign time.
    let key_mismatch = Envelope::sign(body.clone(), payload.clone(), &other_key).unwrap_err();
    assert_eq!(key_mismatch, EnvelopeError::KeyMismatch);
    assert_eq!(key_mismatch.class(), "bad_key");
    assert!(key_mismatch.is_signature_or_key_error());

    // UnsupportedSuite.
    let mut bad_suite = body.clone();
    bad_suite.suite = "rsa-pss".to_owned();
    assert!(!bad_suite.is_ed25519());
    let suite_err = Envelope::sign(bad_suite, payload.clone(), &key).unwrap_err();
    assert_eq!(
        suite_err,
        EnvelopeError::UnsupportedSuite("rsa-pss".to_owned())
    );
    assert_eq!(suite_err.class(), "unsupported");

    // PayloadLength mismatch.
    let len_err = Envelope::sign(body.clone(), b"short".to_vec(), &key).unwrap_err();
    assert_eq!(
        len_err,
        EnvelopeError::PayloadLength {
            declared: payload.len() as u64,
            actual: 5,
        }
    );
    assert_eq!(len_err.class(), "payload_length");
    assert!(len_err.is_payload_error());

    // DigestMismatch (same length, different bytes).
    let mut altered = payload.clone();
    altered[0] ^= 0xff;
    let digest_err = Envelope::sign(body.clone(), altered, &key).unwrap_err();
    assert_eq!(digest_err, EnvelopeError::Id(IdShapeError::DigestMismatch));
    assert_eq!(digest_err.class(), "digest_mismatch");
    assert!(digest_err.is_payload_error());

    // UnsupportedProfile when verifier policy excludes RawBlake3_256.
    let env = Envelope::sign(body, payload, &key).unwrap();
    let atlas_only = ProfileDispatch::new(
        ParsePolicy::only(HashProfile::AtlasChunkSha256Utf8),
        DEFAULT_MAX_CONTENT_BYTES,
    );
    let prof_err = env.verify(&atlas_only).unwrap_err();
    assert_eq!(prof_err.class(), "unsupported_profile");

    // Small-order / weak key rejected with BadKey.
    let mut weak_env = env;
    weak_env.body.key = [0u8; 32];
    let bad_key = weak_env.verify(&dispatch).unwrap_err();
    assert_eq!(bad_key, EnvelopeError::BadKey);
    assert_eq!(bad_key.class(), "bad_key");
    assert!(bad_key.is_signature_or_key_error());
}
