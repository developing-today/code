#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cmp::Ordering;

use id_core::array_order::cmp_address;

#[test]
fn cmp_address_handles_prefixes_and_early_slot_differences() {
    let empty: Vec<Option<Vec<u8>>> = vec![];
    let one_null = vec![None];
    let two_nulls = vec![None, None];
    let null_then_hi = vec![None, Some(vec![0xff])];
    let empty_bytes_only = vec![Some(Vec::new())];
    let a_long = vec![
        Some(b"a".to_vec()),
        Some(b"z".to_vec()),
        Some(b"z".to_vec()),
    ];
    let b_short = vec![Some(b"b".to_vec())];

    assert_eq!(cmp_address(&empty, &empty), Ordering::Equal);
    assert_eq!(cmp_address(&empty, &one_null), Ordering::Less);
    assert_eq!(cmp_address(&one_null, &two_nulls), Ordering::Less);
    assert_eq!(cmp_address(&two_nulls, &null_then_hi), Ordering::Less);
    assert_eq!(
        cmp_address(&null_then_hi, &empty_bytes_only),
        Ordering::Less
    );
    assert_eq!(cmp_address(&a_long, &b_short), Ordering::Less);
    assert_eq!(cmp_address(&b_short, &a_long), Ordering::Greater);
}
