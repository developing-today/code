//! `Body::to_value` / `from_value` and `signature_preimage` determinism
//! oracles (issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519, signature_preimage};

const RAW: HashProfile = HashProfile::RawBlake3_256;

#[test]
fn body_value_roundtrip_and_signature_preimage_are_deterministic() {
    let k = SigningKey::from_bytes(&[17; 32]);
    let payload = b"cbor-value-payload";
    let body = Body {
        domain: "id/cbor/test".to_string(),
        context: "tenant-a".to_string(),
        subject: Some(ContentId::of_bytes(RAW, b"item:1").unwrap()),
        graph: None,
        predecessor: None,
        signer_id: "alice".to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, payload).unwrap(),
        payload_length: payload.len() as u64,
    };

    let val = body.to_value().unwrap();
    let decoded = Body::from_value(&val).unwrap();
    assert_eq!(decoded, body);
    assert_eq!(
        decoded.canonical_bytes().unwrap(),
        body.canonical_bytes().unwrap()
    );

    let p1 = signature_preimage(&body).unwrap();
    let p2 = signature_preimage(&decoded).unwrap();
    assert_eq!(p1, p2);

    let env = Envelope::sign(body, payload.to_vec(), &k).unwrap();
    assert!(env.to_value().is_ok());
}
