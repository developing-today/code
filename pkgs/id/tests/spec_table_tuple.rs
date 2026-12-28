//! Spec-derived test table: `tuple` order-preserving key encoding,
//! all `TupleValue` variants, embedded NUL escaping, NaN rejection, and
//! lexicographic byte-order invariants.
//!
//! Workstream: #20793 (Epic #20785).
//! Source contract: `pkgs/id/crates/id-core/src/tuple.rs:85-410`.
//!
//! Coverage statement:
//! - Covered: `TupleEncoder` + `decode` round-trip for `Null`, `Bytes`
//!   (including embedded `0x00` bytes), `String`, `Bool`, `Int` (min/neg/zero/
//!   pos/max), `Float`, and nested `Tuple`; `float(f64::NAN)` rejection;
//!   strict byte-order preservation for sorted integers, floats, strings,
//!   booleans, and multi-column composite tuples.
//! - Not covered: malformed wire fuzzing and nesting beyond
//!   `MAX_TUPLE_NESTING_DEPTH`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::tuple::{MAX_TUPLE_NESTING_DEPTH, TupleEncoder, TupleValue, decode};

#[test]
fn spec_table_tuple_all_variants_round_trip_and_nan_rejection() {
    assert_eq!(MAX_TUPLE_NESTING_DEPTH, 64);

    let mut enc = TupleEncoder::new();
    enc.null()
        .bytes(&[0x00, 0x01, 0x00, 0xff])
        .string("hello-world")
        .bool(false)
        .bool(true)
        .int(i64::MIN)
        .int(0)
        .int(i64::MAX);
    enc.float(-3.5).unwrap();
    enc.array(|nested| {
        nested.string("inner").int(42);
    });
    let encoded = enc.build();

    let decoded = decode(&encoded).unwrap();
    assert_eq!(decoded.len(), 10);
    assert!(decoded[0].is_null());
    assert_eq!(decoded[1].as_bytes(), Some([0x00, 0x01, 0x00, 0xff].as_slice()));
    assert_eq!(decoded[2].as_str(), Some("hello-world"));
    assert_eq!(decoded[3].as_bool(), Some(false));
    assert_eq!(decoded[4].as_bool(), Some(true));
    assert_eq!(decoded[5].as_int(), Some(i64::MIN));
    assert_eq!(decoded[6].as_int(), Some(0));
    assert_eq!(decoded[7].as_int(), Some(i64::MAX));
    assert_eq!(decoded[8].as_float(), Some(-3.5));
    assert_eq!(
        decoded[9].as_tuple(),
        Some(
            [
                TupleValue::String("inner".to_owned()),
                TupleValue::Int(42),
            ]
            .as_slice()
        )
    );

    // NaN is excluded from ordered tuple floats.
    let mut nan_enc = TupleEncoder::new();
    assert!(nan_enc.float(f64::NAN).is_err());
}

#[test]
fn spec_table_tuple_integer_and_float_byte_order_preservation() {
    let ints: [i64; 9] = [
        i64::MIN,
        -1_000_000,
        -256,
        -1,
        0,
        1,
        256,
        1_000_000,
        i64::MAX,
    ];
    let encoded_ints: Vec<Vec<u8>> = ints
        .iter()
        .map(|&v| {
            let mut e = TupleEncoder::new();
            e.int(v);
            e.build()
        })
        .collect();

    for pair in encoded_ints.windows(2) {
        assert!(
            pair[0] < pair[1],
            "encoded int order violated: {:?} vs {:?}",
            pair[0],
            pair[1]
        );
    }

    let floats: [f64; 7] = [-1000.5, -1.25, -0.001, 0.0, 0.001, 1.25, 1000.5];
    let encoded_floats: Vec<Vec<u8>> = floats
        .iter()
        .map(|&v| {
            let mut e = TupleEncoder::new();
            e.float(v).unwrap();
            e.build()
        })
        .collect();

    for pair in encoded_floats.windows(2) {
        assert!(
            pair[0] < pair[1],
            "encoded float order violated: {:?} vs {:?}",
            pair[0],
            pair[1]
        );
    }
}

#[test]
fn spec_table_tuple_string_bool_and_composite_order() {
    let strings = ["", "a", "aa", "ab", "b", "ba"];
    let encoded_strings: Vec<Vec<u8>> = strings
        .iter()
        .map(|&s| {
            let mut e = TupleEncoder::new();
            e.string(s);
            e.build()
        })
        .collect();
    for pair in encoded_strings.windows(2) {
        assert!(pair[0] < pair[1], "encoded string order violated");
    }

    let mut bf = TupleEncoder::new();
    bf.bool(false);
    let mut bt = TupleEncoder::new();
    bt.bool(true);
    assert!(bf.build() < bt.build());

    // Composite tuple order: first element dominates, second breaks ties.
    let pairs: [(&str, i64); 4] = [("alpha", -1), ("alpha", 0), ("alpha", 5), ("beta", -999)];
    let encoded_pairs: Vec<Vec<u8>> = pairs
        .iter()
        .map(|&(k, n)| {
            let mut e = TupleEncoder::new();
            e.string(k).int(n);
            e.build()
        })
        .collect();
    for w in encoded_pairs.windows(2) {
        assert!(w[0] < w[1], "composite tuple order violated");
    }
}
