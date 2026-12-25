#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::typed_value::{MAX_TUPLE_DEPTH, TypedValue, ValueError};

#[test]
fn empty_and_nested_tuples_roundtrip_and_enforce_max_depth() {
    let empty = TypedValue::tuple(Vec::new());
    assert_eq!(
        TypedValue::decode(&empty.encode())
            .unwrap()
            .as_tuple()
            .unwrap(),
        Vec::new()
    );

    let mut at_limit = TypedValue::null();
    for _ in 0..MAX_TUPLE_DEPTH {
        at_limit = TypedValue::tuple(vec![at_limit]);
    }
    let decoded_ok = TypedValue::decode(&at_limit.encode()).unwrap();
    assert_eq!(decoded_ok, at_limit);

    let over_limit = TypedValue::tuple(vec![at_limit]);
    assert_eq!(
        TypedValue::decode(&over_limit.encode()).unwrap_err(),
        ValueError::DepthLimit
    );
}
