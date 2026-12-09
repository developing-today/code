#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::term::{KIND_CONTENT, KIND_ENVELOPE, Term, TermError};

#[test]
fn reference_digest_must_be_exactly_32_bytes() {
    for kind in [KIND_CONTENT, KIND_ENVELOPE] {
        for bad_len in [0usize, 16, 31, 33, 64] {
            let raw = encode_canonical(&Value::Array(vec![
                Value::UInt(kind),
                Value::Text("raw-blake3-256".to_owned()),
                Value::Bytes(vec![0xaa; bad_len]),
            ]))
            .unwrap();
            let err = Term::from_bytes(&raw).unwrap_err();
            assert!(matches!(err, TermError::Malformed { .. }), "got {err:?}");
        }
    }
}

#[test]
fn trailing_bytes_after_canonical_term_fail_as_cbor_error() {
    let mut bytes = Term::typed(1, b"ok".to_vec()).to_bytes().unwrap();
    bytes.push(0x00);
    let err = Term::from_bytes(&bytes).unwrap_err();
    assert!(matches!(err, TermError::Cbor(_)));
    assert_eq!(err.class(), "malformed");
}
