#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::tuple::TupleEncoder;

#[test]
fn prefix_encoders_match_extended_keys_while_full_fields_isolate_exact_values() {
    let full_str = TupleEncoder::new().string("alpha-beta").int(1).build();
    let str_pref = TupleEncoder::new().string_prefix("alpha").build();
    let exact_short = TupleEncoder::new().string("alpha").build();
    assert!(full_str.starts_with(&str_pref));
    assert!(!full_str.starts_with(&exact_short));

    let full_bytes = TupleEncoder::new().bytes(b"\x01\x00\x02\x03").build();
    let bytes_pref = TupleEncoder::new().bytes_prefix(b"\x01\x00").build();
    assert!(full_bytes.starts_with(&bytes_pref));

    let full_arr = TupleEncoder::new()
        .int(9)
        .array(|a| {
            a.int(1).int(2).int(3);
        })
        .build();
    let arr_pref = TupleEncoder::new()
        .int(9)
        .array_prefix(|a| {
            a.int(1).int(2);
        })
        .build();
    assert!(full_arr.starts_with(&arr_pref));
}
