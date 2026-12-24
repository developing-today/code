#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::tuple::{TupleEncoder, TupleValue, decode};

#[test]
fn null_and_bool_roundtrip_and_preserve_ordering() {
    assert_eq!(decode(&[]).unwrap(), vec![]);

    let encoded = TupleEncoder::new().null().bool(false).bool(true).build();
    let decoded = decode(&encoded).unwrap();
    assert_eq!(
        decoded,
        vec![
            TupleValue::Null,
            TupleValue::Bool(false),
            TupleValue::Bool(true),
        ]
    );

    let k_null = TupleEncoder::new().null().build();
    let k_false = TupleEncoder::new().bool(false).build();
    let k_true = TupleEncoder::new().bool(true).build();
    assert!(k_null < k_false);
    assert!(k_false < k_true);
}
