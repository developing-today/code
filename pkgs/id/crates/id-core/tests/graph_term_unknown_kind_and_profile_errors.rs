#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::term::{KIND_CONTENT, KIND_ENVELOPE, Term, TermError};

#[test]
fn unknown_kind_numbers_are_rejected_as_unsupported() {
    for kind in [3u64, 4, 99, u64::MAX] {
        let raw = encode_canonical(&Value::Array(vec![
            Value::UInt(kind),
            Value::UInt(0),
            Value::Bytes(vec![]),
        ]))
        .unwrap();
        let err = Term::from_bytes(&raw).unwrap_err();
        assert_eq!(err, TermError::UnknownKind(kind));
        assert_eq!(err.class(), "unsupported");
    }
}

#[test]
fn unknown_hash_profiles_on_content_and_envelope_refs_are_rejected() {
    for kind in [KIND_CONTENT, KIND_ENVELOPE] {
        let raw = encode_canonical(&Value::Array(vec![
            Value::UInt(kind),
            Value::Text("sha512-unknown".to_owned()),
            Value::Bytes(vec![0u8; 32]),
        ]))
        .unwrap();
        let err = Term::from_bytes(&raw).unwrap_err();
        assert_eq!(err, TermError::UnknownProfile("sha512-unknown".to_owned()));
        assert_eq!(err.class(), "unsupported");
    }
}
