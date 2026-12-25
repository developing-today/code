#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::tuple::{MAX_TUPLE_NESTING_DEPTH, TupleEncoder, TupleValue, decode};

#[test]
fn encodes_and_decodes_all_tuple_value_variants() {
    let mut enc = TupleEncoder::new();
    enc.null()
        .bool(false)
        .bool(true)
        .int(-42)
        .int(0)
        .int(9001)
        .string("hello")
        .bytes(&[0x00, 0x01, 0xff])
        .array(|inner| {
            inner.string("nested").int(7);
        });
    enc.float(1.5).unwrap();
    let bytes = enc.build();

    let decoded = decode(&bytes).unwrap();
    assert!(decoded[0].is_null());
    assert_eq!(decoded[1].as_bool(), Some(false));
    assert_eq!(decoded[2].as_bool(), Some(true));
    assert_eq!(decoded[3].as_int(), Some(-42));
    assert_eq!(decoded[4].as_int(), Some(0));
    assert_eq!(decoded[5].as_int(), Some(9001));
    assert_eq!(decoded[6].as_str(), Some("hello"));
    assert_eq!(decoded[7].as_bytes(), Some(&[0x00, 0x01, 0xff][..]));
    let nested = decoded[8].as_tuple().unwrap();
    assert_eq!(nested[0], TupleValue::String("nested".to_owned()));
    assert_eq!(nested[1], TupleValue::Int(7));
    assert_eq!(decoded[9].as_float(), Some(1.5));
    assert_eq!(MAX_TUPLE_NESTING_DEPTH, 64);
}

#[test]
fn integer_and_string_encodings_preserve_lexicographic_order() {
    let a = TupleEncoder::new().int(-100).build();
    let b = TupleEncoder::new().int(0).build();
    let c = TupleEncoder::new().int(100).build();
    assert!(a < b && b < c);

    let s1 = TupleEncoder::new().string("alpha").build();
    let s2 = TupleEncoder::new().string("beta").build();
    assert!(s1 < s2);
}
