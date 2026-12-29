#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::tuple::{MAX_TUPLE_NESTING_DEPTH, TupleEncoder, decode};

fn encode_nested(depth: usize) -> Vec<u8> {
    fn recurse(enc: &mut TupleEncoder, remaining: usize) {
        if remaining == 0 {
            enc.int(1);
        } else {
            enc.array(|inner| recurse(inner, remaining - 1));
        }
    }
    let mut enc = TupleEncoder::new();
    recurse(&mut enc, depth);
    enc.build()
}

#[test]
fn decode_enforces_exact_max_tuple_nesting_depth_ceiling() {
    assert_eq!(MAX_TUPLE_NESTING_DEPTH, 64);

    let at_limit = encode_nested(MAX_TUPLE_NESTING_DEPTH);
    assert!(decode(&at_limit).is_ok());

    let over_limit = encode_nested(MAX_TUPLE_NESTING_DEPTH + 1);
    assert!(decode(&over_limit).is_err());
}
