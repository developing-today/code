//! Part C profile compatibility, consumer side (issue #10211;
//! parent #9135, statements S2.7–S2.9; design
//! `doc/2026-11-13T03-40-00Z_design_id-atlas-summit/part-c/versioned-design.md`,
//! section "#9135 store placement adapter").
//!
//! Oracle: **golden** — the id-sync consumer accepts the exact legacy
//! artifact profile and the new versioned profile without changing
//! legacy wire bytes or adding EnvelopeId to the signed preimage.
//!
//! The two profiles a stored record can be in (see
//! `id_sync::artifact::record_profile`):
//!
//! - the legacy profile, [`LEGACY_PROFILE`]: a JSON `SignedArtifact`
//!   whose hash and signature cover the bare compact-JSON preimage.
//!   Its bytes are pinned by the golden vectors of slice 9110-11
//!   (#10176, `legacy_artifact_vectors.rs`); this file re-uses the
//!   first vector and asserts the consumer side of it — the record is
//!   classified as legacy, parses back, and verifies — rather than
//!   re-pinning the writer.
//! - the versioned profile: a deterministic-CBOR signed envelope
//!   (`id_core::signed_envelope`), whose signature covers a domain
//!   prefix, the length-framed domain, then the canonical body. The
//!   envelope's own ID is computed over the complete envelope after
//!   signing and is never part of that preimage.
//!
//! This is a consumer integration assertion, not a second canonical
//! codec design: every byte-level expectation below is produced by
//! the production writers and checked through the production readers.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{
    Body, Envelope, PayloadId, SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519, signature_preimage,
};
use id_sync::artifact::{ProfileError, RecordProfile, SignedArtifact, record_profile};

/// RFC 8032 section 7.1 TEST 1 secret key — the same key the legacy
/// golden vectors (#10176) are pinned against.
const SEED: &str = "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60";
/// Its public key, the legacy artifact `author`.
const AUTHOR: &str = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";

/// The first legacy golden vector (#10176): preimage, hash, signature.
const PREIMAGE_1: &str = concat!(
    r#"{"author":"d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a","#,
    r#""seq":1,"prev":"","kind":"document","#,
    r#""body":{"content":{"tags":["a","b"],"text":"hello"},"media_type":"application/json"}}"#,
);
const HASH_1: &str = "afab18aed3d6447b6b33fb3441d43f9e1ea909c4d3ef0335674670bbe412bc37";
const SIGNATURE_1: &str = concat!(
    "c3f88bd41c1b6e429225a77516969678525bb153cb83dc290a2d906629c6e7af",
    "17bd385316162578a1de719fde90f96de61e7a4a08c3a267f0fa159d039cc20e",
);

const RAW: HashProfile = HashProfile::RawBlake3_256;

fn unhex<const N: usize>(text: &str) -> [u8; N] {
    let bytes: Vec<u8> = (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect();
    <[u8; N]>::try_from(bytes).unwrap()
}

fn key() -> SigningKey {
    SigningKey::from_bytes(&unhex::<32>(SEED))
}

fn document_body() -> serde_json::Value {
    serde_json::json!({
        "media_type": "application/json",
        "content": {"text": "hello", "tags": ["a", "b"]},
    })
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && haystack
            .windows(needle.len())
            .any(|window| window == needle)
}

/// The legacy record, exactly as the production writer emits it: the
/// consumer classifies it as the legacy profile, and the artifact it
/// parses back verifies under the receipt check with its pinned hash
/// and signature — the legacy wire bytes are unchanged.
#[test]
fn legacy_profile_record_is_classified_and_accepted_byte_for_byte() {
    let artifact = SignedArtifact::sign(&key(), 1, "", "document", document_body()).unwrap();
    assert_eq!(artifact.author, AUTHOR);
    assert_eq!(artifact.hash, HASH_1);
    assert_eq!(artifact.signature, SIGNATURE_1);

    // The wire form is the signed preimage with the hash and signature
    // carried beside the signed fields, byte for byte.
    let wire = serde_json::to_string(&artifact).unwrap();
    let expected = format!(
        "{},\"hash\":\"{HASH_1}\",\"signature\":\"{SIGNATURE_1}\"}}",
        &PREIMAGE_1[..PREIMAGE_1.len() - 1]
    );
    assert_eq!(wire, expected);

    assert_eq!(
        record_profile(wire.as_bytes()).unwrap(),
        RecordProfile::LegacyArtifactJson
    );

    // Consumer acceptance: parse the wire form back and run the same
    // checks receipt runs — hash, signature, and the kind rules.
    let received: SignedArtifact = serde_json::from_str(&wire).unwrap();
    assert_eq!(received, artifact);
    received.verify().unwrap();
    assert!(received.parsed().unwrap().is_some());
}

/// The versioned record: a signed envelope's canonical CBOR bytes are
/// classified as the envelope profile, decode back to the same
/// envelope, and verify through the profile dispatch.
#[test]
fn envelope_profile_record_is_classified_and_accepted() {
    let payload = b"part-c profile compat payload".to_vec();
    let body = Body {
        domain: "part-c/profile-compat".to_string(),
        context: "consumer-test".to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "part-c-consumer".to_string(),
        key: key().verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    let envelope = Envelope::sign(body, payload, &key()).unwrap();

    let bytes = envelope.canonical_bytes().unwrap();
    assert!((0xa0..=0xbb).contains(&bytes[0]));
    assert_eq!(
        record_profile(&bytes).unwrap(),
        RecordProfile::SignedEnvelopeCbor
    );

    let received = Envelope::decode(&bytes).unwrap();
    assert_eq!(received, envelope);
    received.verify(&ProfileDispatch::default()).unwrap();
}

/// The envelope ID is an identity of the complete signed envelope,
/// computed after signing; it is not part of the signed preimage, and
/// changing the signature changes the ID while the body, the payload
/// ID and the preimage stay exactly as they were.
#[test]
fn envelope_id_is_outside_the_signed_preimage() {
    let payload = b"envelope identity stays out of the preimage".to_vec();
    let body = Body {
        domain: "part-c/profile-compat".to_string(),
        context: "consumer-test".to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "part-c-consumer".to_string(),
        key: key().verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    let envelope = Envelope::sign(body, payload, &key()).unwrap();

    // The preimage is exactly the fixed domain prefix, the
    // length-framed domain, then the canonical body — nothing else,
    // in particular not the envelope's own ID.
    let preimage = signature_preimage(&envelope.body).unwrap();
    let mut expected = Vec::new();
    expected.extend_from_slice(SIGNATURE_DOMAIN_PREFIX);
    expected.extend_from_slice(
        &u32::try_from(envelope.body.domain.len())
            .unwrap()
            .to_be_bytes(),
    );
    expected.extend_from_slice(envelope.body.domain.as_bytes());
    expected.extend_from_slice(&envelope.body.canonical_bytes().unwrap());
    assert_eq!(preimage, expected);

    let envelope_id = envelope.id(RAW).unwrap();
    let id_digest = envelope_id.content_id().digest();
    assert!(!contains(&preimage, id_digest));

    // A different signature over the same body yields a different
    // envelope ID; the body, its payload ID and the preimage the
    // signature covers are untouched.
    let mut resigned = envelope.clone();
    resigned.signature[0] ^= 0xff;
    assert_ne!(
        resigned.id(RAW).unwrap(),
        envelope.id(RAW).unwrap(),
        "changing the signature must change the envelope ID"
    );
    assert_eq!(resigned.body, envelope.body);
    assert_eq!(resigned.body.payload_id, envelope.body.payload_id);
    assert_eq!(
        signature_preimage(&resigned.body).unwrap(),
        preimage,
        "the preimage is a function of the body alone"
    );
}

/// Bytes that open neither profile are reported, never guessed at —
/// including JSON with leading whitespace, which the legacy parser
/// would otherwise accept if a reader tried each parser in turn.
#[test]
fn unknown_record_bytes_are_reported_not_guessed() {
    assert_eq!(record_profile(b""), Err(ProfileError::Empty));
    assert_eq!(
        record_profile(b"[1,2,3]"),
        Err(ProfileError::Unrecognized(b'['))
    );
    assert_eq!(
        record_profile(b" {\"author\":\"x\"}"),
        Err(ProfileError::Unrecognized(b' '))
    );
}
