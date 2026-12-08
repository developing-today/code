#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::tuple::TupleValue;

#[test]
fn tuple_value_accessors_match_only_their_own_variant() {
    let null = TupleValue::Null;
    assert!(null.is_null());
    assert_eq!(null.as_str(), None);
    assert_eq!(null.as_bytes(), None);
    assert_eq!(null.as_int(), None);
    assert_eq!(null.as_float(), None);
    assert_eq!(null.as_bool(), None);
    assert_eq!(null.as_tuple(), None);

    let b = TupleValue::Bytes(vec![1, 2]);
    assert_eq!(b.as_bytes(), Some(&[1u8, 2][..]));
    assert!(!b.is_null());

    let s = TupleValue::String("hi".to_owned());
    assert_eq!(s.as_str(), Some("hi"));

    let i = TupleValue::Int(-5);
    assert_eq!(i.as_int(), Some(-5));

    let f = TupleValue::Float(2.5);
    assert_eq!(f.as_float(), Some(2.5));

    let bl = TupleValue::Bool(true);
    assert_eq!(bl.as_bool(), Some(true));

    let t = TupleValue::Tuple(vec![TupleValue::Int(1)]);
    assert_eq!(t.as_tuple(), Some(&[TupleValue::Int(1)][..]));
}
