#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::tuple::{TupleEncoder, TupleValue, decode};

#[test]
fn nested_arrays_escape_null_and_roundtrip_multiple_levels() {
    let key = TupleEncoder::new()
        .array(|a| {
            a.null().string("mid").array(|b| {
                b.null().int(7);
            });
        })
        .null()
        .build();

    let decoded = decode(&key).unwrap();
    assert_eq!(
        decoded,
        vec![
            TupleValue::Tuple(vec![
                TupleValue::Null,
                TupleValue::String("mid".to_owned()),
                TupleValue::Tuple(vec![TupleValue::Null, TupleValue::Int(7)]),
            ]),
            TupleValue::Null,
        ]
    );
}
