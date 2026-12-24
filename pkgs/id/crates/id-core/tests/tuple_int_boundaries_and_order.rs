#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::tuple::{TupleEncoder, TupleValue, decode};

#[test]
fn int_boundaries_roundtrip_and_preserve_signed_order() {
    let values: [i64; 15] = [
        i64::MIN,
        i64::MIN + 1,
        -(1i64 << 32),
        -65_536,
        -256,
        -255,
        -1,
        0,
        1,
        255,
        256,
        65_535,
        65_536,
        i64::MAX - 1,
        i64::MAX,
    ];

    let mut keys = Vec::new();
    for v in values {
        let key = TupleEncoder::new().int(v).build();
        assert_eq!(decode(&key).unwrap(), vec![TupleValue::Int(v)]);
        keys.push(key);
    }

    for pair in keys.windows(2) {
        assert!(pair[0] < pair[1], "{:?} !< {:?}", pair[0], pair[1]);
    }
}
