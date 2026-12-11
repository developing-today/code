#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::Value;
use id_core::graph::term::{MAX_TERM_BYTES, Term, TermError, Triple};

#[test]
fn triple_rejects_non_array_wrong_arity_and_invalid_child_terms() {
    assert!(matches!(
        Triple::from_value(&Value::UInt(1)),
        Err(TermError::Malformed { what: "triple", .. })
    ));

    let valid = Term::typed(1, b"x".to_vec()).to_value().unwrap();
    assert!(matches!(
        Triple::from_value(&Value::Array(vec![valid.clone(), valid.clone()])),
        Err(TermError::Malformed { what: "triple", .. })
    ));

    let bad_kind = Value::Array(vec![Value::UInt(9), Value::UInt(0), Value::Bytes(vec![])]);
    assert_eq!(
        Triple::from_value(&Value::Array(vec![valid.clone(), valid, bad_kind])),
        Err(TermError::UnknownKind(9))
    );

    let huge = Triple::new(
        Term::typed(1, vec![0u8; MAX_TERM_BYTES + 1]),
        Term::typed(1, vec![]),
        Term::typed(1, vec![]),
    );
    assert_eq!(
        huge.to_bytes(),
        Err(TermError::TooLarge {
            len: MAX_TERM_BYTES + 1
        })
    );
}
