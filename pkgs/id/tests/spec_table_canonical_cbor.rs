//! Spec-derived test table: `canonical_cbor` shortest-form integer/primitive
//! encodings, canonical map key sort order, `RecordSpec` validation, and
//! `MAX_NESTING_DEPTH` boundary.
//!
//! Workstream: #20793 (Epic #20785; Refs #10192).
//! Source contract: `pkgs/id/crates/id-core/src/canonical_cbor.rs:9-26, 113-193, 200-206, 365-405`.
//!
//! Coverage statement:
//! - Covered: exact byte encodings for all shortest-form unsigned/signed integer width
//!   transitions (`23`/`24`, `255`/`256`, `65535`/`65536`, `u32::MAX`/`u32::MAX+1`, `u64::MAX`,
//!   `-1`, `-24`/`-25`, `i64::MIN`), primitives (`Null`, `Bool`), encoded-byte map key sort
//!   order, `validate_record` critical vs non-critical fields, and `MAX_NESTING_DEPTH` (64).
//! - Not covered: malformed non-canonical decode matrix (covered under #20789).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{
    CborError, MAX_NESTING_DEPTH, RecordSpec, Value, decode_canonical, encode_canonical,
    validate_record,
};

#[test]
fn spec_table_canonical_cbor_primitive_and_integer_width_boundaries() {
    let table: Vec<(&str, Value, Vec<u8>)> = vec![
        ("null", Value::Null, vec![0xf6]),
        ("bool_false", Value::Bool(false), vec![0xf4]),
        ("bool_true", Value::Bool(true), vec![0xf5]),
        ("uint_0", Value::UInt(0), vec![0x00]),
        ("uint_23_inline_max", Value::UInt(23), vec![0x17]),
        ("uint_24_u8_min", Value::UInt(24), vec![0x18, 0x18]),
        ("uint_255_u8_max", Value::UInt(255), vec![0x18, 0xff]),
        ("uint_256_u16_min", Value::UInt(256), vec![0x19, 0x01, 0x00]),
        (
            "uint_65535_u16_max",
            Value::UInt(65_535),
            vec![0x19, 0xff, 0xff],
        ),
        (
            "uint_65536_u32_min",
            Value::UInt(65_536),
            vec![0x1a, 0x00, 0x01, 0x00, 0x00],
        ),
        (
            "uint_u32_max",
            Value::UInt(u32::MAX as u64),
            vec![0x1a, 0xff, 0xff, 0xff, 0xff],
        ),
        (
            "uint_u32_max_plus_1_u64_min",
            Value::UInt(u32::MAX as u64 + 1),
            vec![0x1b, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00],
        ),
        (
            "uint_u64_max",
            Value::UInt(u64::MAX),
            vec![0x1b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
        ),
        ("int_neg_1", Value::Int(-1), vec![0x20]),
        ("int_neg_24_inline_min", Value::Int(-24), vec![0x37]),
        ("int_neg_25_u8_min", Value::Int(-25), vec![0x38, 0x18]),
        (
            "int_i64_min",
            Value::Int(i64::MIN),
            vec![0x3b, 0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
        ),
        ("empty_bytes", Value::Bytes(vec![]), vec![0x40]),
        ("empty_text", Value::Text(String::new()), vec![0x60]),
        ("empty_array", Value::Array(vec![]), vec![0x80]),
        ("empty_map", Value::Map(vec![]), vec![0xa0]),
    ];

    for (row_id, val, expected_bytes) in &table {
        let encoded = encode_canonical(val).unwrap();
        assert_eq!(
            encoded, *expected_bytes,
            "{row_id} (canonical_cbor.rs:113-155): encode mismatch"
        );
        let decoded = decode_canonical(&encoded).unwrap();
        assert_eq!(
            decoded, *val,
            "{row_id} (canonical_cbor.rs:272-372): decode round-trip mismatch"
        );
    }
}

#[test]
fn spec_table_canonical_cbor_map_key_sort_order_and_record_spec() {
    // Contract (canonical_cbor.rs:11, 162-183): keys sorted by encoded bytes:
    // UInt(0)=[0x00] < Int(-1)=[0x20] < Text("a")=[0x61,0x61] < Text("z")=[0x61,0x7a] < Text("aa")=[0x62,0x61,0x61]
    let unsorted = Value::Map(vec![
        (Value::Text("aa".into()), Value::UInt(5)),
        (Value::Text("z".into()), Value::UInt(4)),
        (Value::Int(-1), Value::UInt(2)),
        (Value::Text("a".into()), Value::UInt(3)),
        (Value::UInt(0), Value::UInt(1)),
    ]);
    let encoded = encode_canonical(&unsorted).unwrap();
    let Value::Map(sorted_entries) = decode_canonical(&encoded).unwrap() else {
        panic!("expected map");
    };
    let keys: Vec<Value> = sorted_entries.into_iter().map(|(k, _)| k).collect();
    assert_eq!(
        keys,
        vec![
            Value::UInt(0),
            Value::Int(-1),
            Value::Text("a".into()),
            Value::Text("z".into()),
            Value::Text("aa".into()),
        ]
    );

    // RecordSpec validation table (canonical_cbor.rs:20-25, 375-405).
    let spec = RecordSpec {
        known_fields: &["v", "domain"],
        critical_fields: &["v", "domain", "future_crit"],
    };
    let ok_known = Value::Map(vec![(Value::Text("v".into()), Value::UInt(1))]);
    let ok_unknown_non_crit = Value::Map(vec![
        (Value::Text("v".into()), Value::UInt(1)),
        (Value::Text("optional_ext".into()), Value::Bool(true)),
    ]);
    let err_unknown_crit = Value::Map(vec![
        (Value::Text("v".into()), Value::UInt(1)),
        (Value::Text("future_crit".into()), Value::UInt(2)),
    ]);

    assert_eq!(validate_record(&ok_known, &spec), Ok(()));
    assert_eq!(validate_record(&ok_unknown_non_crit, &spec), Ok(()));
    assert_eq!(
        validate_record(&err_unknown_crit, &spec),
        Err(CborError::UnknownCriticalField {
            field: "future_crit".to_string(),
        })
    );
    assert_eq!(
        validate_record(&Value::Array(vec![]), &spec),
        Err(CborError::InvalidMapKey)
    );
}

#[test]
fn spec_table_canonical_cbor_nesting_depth_boundary() {
    assert_eq!(MAX_NESTING_DEPTH, 64);

    // Exact depth == MAX_NESTING_DEPTH: 64 nested 1-element arrays wrapping UInt(0) at depth 64.
    let mut at_limit = Value::UInt(0);
    for _ in 0..MAX_NESTING_DEPTH {
        at_limit = Value::Array(vec![at_limit]);
    }
    let encoded = encode_canonical(&at_limit).unwrap();
    assert_eq!(decode_canonical(&encoded).unwrap(), at_limit);

    // Depth == MAX_NESTING_DEPTH + 1 (65) must reject on both encode and decode.
    let over_limit = Value::Array(vec![at_limit]);
    assert_eq!(
        encode_canonical(&over_limit),
        Err(CborError::TooDeeplyNested)
    );

    let mut raw_over = vec![0x81u8; (MAX_NESTING_DEPTH as usize) + 1];
    raw_over.push(0x00);
    assert_eq!(decode_canonical(&raw_over), Err(CborError::TooDeeplyNested));
}
