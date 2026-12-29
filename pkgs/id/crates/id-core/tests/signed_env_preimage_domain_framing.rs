#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::Value;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile, IdShapeError};
use id_core::signed_envelope::{
    BODY_VERSION, Body, Envelope, EnvelopeError, EnvelopeId, LogicalGraphId, MAX_LABEL_BYTES,
    PayloadId, SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519, signature_preimage,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_body(key: &SigningKey, payload: &[u8]) -> Body {
    Body {
        domain: "id/atlas".to_owned(),
        context: "tenant-a".to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(HashProfile::RawBlake3_256, payload).unwrap(),
        payload_length: payload.len() as u64,
    }
}

#[test]
fn signature_preimage_matches_exact_domain_framed_layout() {
    let key = signing_key(13);
    let payload = b"preimage-check".to_vec();
    let body = make_body(&key, &payload);

    let preimage = signature_preimage(&body).unwrap();
    let body_bytes = body.canonical_bytes().unwrap();

    let mut expected = Vec::new();
    expected.extend_from_slice(SIGNATURE_DOMAIN_PREFIX);
    expected.extend_from_slice(&u32::try_from(body.domain.len()).unwrap().to_be_bytes());
    expected.extend_from_slice(body.domain.as_bytes());
    expected.extend_from_slice(&body_bytes);

    assert_eq!(preimage, expected);
    let _ = (
        BODY_VERSION,
        MAX_LABEL_BYTES,
        Value::Null,
        EnvelopeError::BadKey,
        IdShapeError::DigestMismatch,
        EnvelopeId::from_content_id,
        LogicalGraphId::new,
        ContentId::of_bytes,
        ProfileDispatch::default,
        Envelope::decode,
    );
}
