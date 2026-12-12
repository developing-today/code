#![allow(clippy::unwrap_used, clippy::expect_used)]

//! #22998: `Body::to_value` / `Body::from_value` bound `signer_id` to
//! the same 1..=256-byte label rule as `domain` and `context`, so an
//! empty or multi-kilobyte signer ID fails Stage 1 instead of burning
//! a full Ed25519 verification in Stage 2 before Stage 3 rejects it.

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::Value;
use id_core::hash_profile::HashProfile;
use id_core::signed_envelope::{Body, EnvelopeError, MAX_LABEL_BYTES, PayloadId, SUITE_ED25519};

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

fn set_signer_id(value: &mut Value, signer_id: &str) {
    // `to_value` always produces a map with a signer_id entry; if the
    // fixture ever stops doing so, the caller's `unwrap_err` fails the
    // test instead of silently passing.
    let Value::Map(entries) = value else {
        return;
    };
    let entry = entries
        .iter_mut()
        .find(|(key, _)| matches!(key, Value::Text(name) if name == "signer_id"))
        .map(|(_, entry)| entry)
        .unwrap();
    *entry = Value::Text(signer_id.to_owned());
}

#[test]
fn body_canonical_bytes_bounds_signer_id_like_other_labels() {
    let key = signing_key(23);
    let payload = b"signer-id-bound".to_vec();

    let mut exact = make_body(&key, &payload);
    exact.signer_id = "s".repeat(MAX_LABEL_BYTES);
    assert!(exact.canonical_bytes().is_ok());

    let mut over = make_body(&key, &payload);
    over.signer_id = "s".repeat(MAX_LABEL_BYTES + 1);
    let err = over.canonical_bytes().unwrap_err();
    assert_eq!(err.class(), "malformed");
    assert!(matches!(
        err,
        EnvelopeError::Field {
            field: "signer_id",
            ..
        }
    ));

    let mut empty = make_body(&key, &payload);
    empty.signer_id = String::new();
    let err = empty.canonical_bytes().unwrap_err();
    assert_eq!(err.class(), "malformed");
    assert!(matches!(
        err,
        EnvelopeError::Field {
            field: "signer_id",
            ..
        }
    ));
}

#[test]
fn body_from_value_rejects_empty_and_overlong_signer_id() {
    let key = signing_key(23);
    let payload = b"signer-id-bound".to_vec();
    let body = make_body(&key, &payload);

    let mut over = body.to_value().unwrap();
    set_signer_id(&mut over, &"s".repeat(MAX_LABEL_BYTES + 1));
    let err = Body::from_value(&over).unwrap_err();
    assert_eq!(err.class(), "malformed");
    assert!(matches!(
        err,
        EnvelopeError::Field {
            field: "signer_id",
            ..
        }
    ));

    let mut empty = body.to_value().unwrap();
    set_signer_id(&mut empty, "");
    let err = Body::from_value(&empty).unwrap_err();
    assert_eq!(err.class(), "malformed");
    assert!(matches!(
        err,
        EnvelopeError::Field {
            field: "signer_id",
            ..
        }
    ));

    assert!(Body::from_value(&body.to_value().unwrap()).is_ok());
}
