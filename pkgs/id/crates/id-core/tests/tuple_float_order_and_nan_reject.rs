#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::tuple::{TupleEncoder, TupleValue, decode};

#[test]
fn float_rejects_nan_canonicalizes_neg_zero_and_sorts_strictly() {
    assert!(TupleEncoder::new().float(f64::NAN).is_err());

    let k_neg_zero = TupleEncoder::new().float(-0.0).unwrap().build();
    let k_pos_zero = TupleEncoder::new().float(0.0).unwrap().build();
    assert_eq!(k_neg_zero, k_pos_zero);

    let ordered = [
        f64::NEG_INFINITY,
        -1e100,
        -1.5,
        -f64::MIN_POSITIVE,
        0.0,
        f64::MIN_POSITIVE,
        1.5,
        1e100,
        f64::INFINITY,
    ];
    let mut keys = Vec::new();
    for v in ordered {
        let key = TupleEncoder::new().float(v).unwrap().build();
        assert_eq!(decode(&key).unwrap(), vec![TupleValue::Float(v)]);
        keys.push(key);
    }

    for pair in keys.windows(2) {
        assert!(pair[0] < pair[1], "{:?} !< {:?}", pair[0], pair[1]);
    }
}
