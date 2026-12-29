#![allow(missing_docs)]

use id_core::canonical_cbor::{
    CborError, MAX_NESTING_DEPTH, RecordSpec, Value, decode_canonical, encode_canonical,
    validate_record,
};

#[test]
fn scalar_and_nested_round_trip_uses_shortest_canonical_forms() -> Result<(), CborError> {
    let cases = [
        Value::Null,
        Value::Bool(false),
        Value::Bool(true),
        Value::UInt(0),
        Value::UInt(23),
        Value::UInt(24),
        Value::UInt(255),
        Value::UInt(256),
        Value::UInt(65_535),
        Value::UInt(65_536),
        Value::UInt(u64::MAX),
        Value::Int(-1),
        Value::Int(-24),
        Value::Int(-25),
        Value::Int(i64::MIN),
        Value::Bytes(vec![0x00, 0xde, 0xad, 0xbe, 0xef]),
        Value::Text("canonical-cbor-\u{2713}".to_owned()),
        Value::Array(vec![
            Value::Null,
            Value::UInt(7),
            Value::Text("item".to_owned()),
        ]),
    ];

    for value in cases {
        let encoded = encode_canonical(&value)?;
        let decoded = decode_canonical(&encoded)?;
        assert_eq!(decoded, value);
    }
    Ok(())
}

#[test]
fn map_encoding_sorts_keys_and_rejects_duplicates_or_invalid_keys() -> Result<(), CborError> {
    let unsorted = Value::Map(vec![
        (Value::Text("zeta".to_owned()), Value::UInt(3)),
        (Value::Text("b".to_owned()), Value::UInt(2)),
        (Value::Text("a".to_owned()), Value::UInt(1)),
        (Value::UInt(5), Value::Bool(true)),
    ]);

    let bytes = encode_canonical(&unsorted)?;
    let decoded = decode_canonical(&bytes)?;
    assert_eq!(decoded.get_text("a"), Some(&Value::UInt(1)));
    assert_eq!(decoded.get_text("b"), Some(&Value::UInt(2)));
    assert_eq!(decoded.get_text("zeta"), Some(&Value::UInt(3)));

    let dup_map = Value::Map(vec![
        (Value::Text("k".to_owned()), Value::UInt(1)),
        (Value::Text("k".to_owned()), Value::UInt(2)),
    ]);
    assert_eq!(encode_canonical(&dup_map), Err(CborError::DuplicateKey));

    let bad_key_map = Value::Map(vec![(Value::Bool(true), Value::UInt(1))]);
    assert_eq!(
        encode_canonical(&bad_key_map),
        Err(CborError::InvalidMapKey)
    );
    Ok(())
}

#[test]
fn decoder_rejects_non_shortest_indefinite_trailing_and_out_of_order() {
    // Non-shortest UInt(5) encoded with 1-byte argument (0x18 0x05).
    assert_eq!(
        decode_canonical(&[0x18, 0x05]),
        Err(CborError::NonShortestForm)
    );
    // Indefinite-length array (0x9f ... 0xff).
    assert_eq!(
        decode_canonical(&[0x9f, 0xff]),
        Err(CborError::IndefiniteLength)
    );
    // Trailing byte after CBOR null (0xf6).
    assert_eq!(
        decode_canonical(&[0xf6, 0x00]),
        Err(CborError::TrailingBytes)
    );
    // Unsupported float16 (0xf9 ...).
    assert_eq!(
        decode_canonical(&[0xf9, 0x00, 0x00]),
        Err(CborError::UnsupportedType { byte: 0xf9 })
    );
    // Empty input.
    assert_eq!(decode_canonical(&[]), Err(CborError::UnexpectedEof));
    // Map with out-of-order text keys: {"b": 1, "a": 2}.
    let out_of_order = [0xa2, 0x61, b'b', 0x01, 0x61, b'a', 0x02];
    assert_eq!(
        decode_canonical(&out_of_order),
        Err(CborError::KeysOutOfOrder)
    );
    // Map with duplicate text keys: {"a": 1, "a": 2}.
    let duplicate = [0xa2, 0x61, b'a', 0x01, 0x61, b'a', 0x02];
    assert_eq!(decode_canonical(&duplicate), Err(CborError::DuplicateKey));
    // Invalid UTF-8 text string of length 1 containing 0xff.
    assert_eq!(decode_canonical(&[0x61, 0xff]), Err(CborError::InvalidUtf8));
}

#[test]
fn nesting_depth_bound_enforced_on_both_encode_and_decode() -> Result<(), CborError> {
    let mut at_limit = Value::Null;
    for _ in 0..MAX_NESTING_DEPTH {
        at_limit = Value::Array(vec![at_limit]);
    }
    let encoded = encode_canonical(&at_limit)?;
    assert_eq!(decode_canonical(&encoded)?, at_limit);

    let over_limit = Value::Array(vec![at_limit]);
    assert_eq!(
        encode_canonical(&over_limit),
        Err(CborError::TooDeeplyNested)
    );

    let mut hostile = vec![0x81; (MAX_NESTING_DEPTH as usize) + 1];
    hostile.push(0xf6);
    assert_eq!(decode_canonical(&hostile), Err(CborError::TooDeeplyNested));
    Ok(())
}

#[test]
fn validate_record_enforces_critical_fields_and_text_keys() {
    let spec = RecordSpec {
        known_fields: &["v", "kind"],
        critical_fields: &["v", "must_understand"],
    };

    let valid = Value::Map(vec![
        (Value::Text("v".to_owned()), Value::UInt(1)),
        (Value::Text("optional_future".to_owned()), Value::Bool(true)),
    ]);
    assert_eq!(validate_record(&valid, &spec), Ok(()));

    let unknown_critical = Value::Map(vec![
        (Value::Text("v".to_owned()), Value::UInt(1)),
        (Value::Text("must_understand".to_owned()), Value::UInt(9)),
    ]);
    assert_eq!(
        validate_record(&unknown_critical, &spec),
        Err(CborError::UnknownCriticalField {
            field: "must_understand".to_owned()
        })
    );

    let int_keyed = Value::Map(vec![(Value::UInt(1), Value::Text("bad".to_owned()))]);
    assert_eq!(
        validate_record(&int_keyed, &spec),
        Err(CborError::NonTextRecordKey)
    );
    assert_eq!(
        validate_record(&Value::Array(Vec::new()), &spec),
        Err(CborError::InvalidMapKey)
    );
}
