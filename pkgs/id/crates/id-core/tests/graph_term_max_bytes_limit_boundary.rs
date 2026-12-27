#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::term::{KIND_TYPED, MAX_TERM_BYTES, Term, TermError};

#[test]
fn max_term_bytes_succeeds_and_one_byte_over_fails_both_encode_and_decode() {
    assert_eq!(MAX_TERM_BYTES, 64 * 1024);

    let at_limit = Term::typed(1, vec![0xab; MAX_TERM_BYTES]);
    let encoded = at_limit.to_bytes().unwrap();
    assert_eq!(Term::from_bytes(&encoded).unwrap(), at_limit);

    let over_limit = Term::typed(1, vec![0xab; MAX_TERM_BYTES + 1]);
    assert_eq!(
        over_limit.to_bytes(),
        Err(TermError::TooLarge {
            len: MAX_TERM_BYTES + 1
        })
    );

    let raw_over = encode_canonical(&Value::Array(vec![
        Value::UInt(KIND_TYPED),
        Value::UInt(1),
        Value::Bytes(vec![0xab; MAX_TERM_BYTES + 1]),
    ]))
    .unwrap();
    assert_eq!(
        Term::from_bytes(&raw_over),
        Err(TermError::TooLarge {
            len: MAX_TERM_BYTES + 1
        })
    );
}
