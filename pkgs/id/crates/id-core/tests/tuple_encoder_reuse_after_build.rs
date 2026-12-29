#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::tuple::{TupleEncoder, TupleValue, decode};

#[test]
fn encoder_resets_buffer_on_build_for_clean_reuse() {
    let mut enc = TupleEncoder::default();
    let first = enc.string("one").int(1).build();
    let second = enc.string("two").int(2).build();
    let empty = enc.build();

    assert_eq!(
        decode(&first).unwrap(),
        vec![TupleValue::String("one".to_owned()), TupleValue::Int(1)]
    );
    assert_eq!(
        decode(&second).unwrap(),
        vec![TupleValue::String("two".to_owned()), TupleValue::Int(2)]
    );
    assert_eq!(empty, [] as [u8; 0]);
}
