//! Integration tests for canonical CBOR encoding, strict decoding
//! rejections, depth bounds, and critical-field record validation (#10181).

use id_core::canonical_cbor::{
    CborError, MAX_NESTING_DEPTH, RecordSpec, Value, decode_canonical, encode_canonical,
    validate_record,
};

#[test]
fn canonical_round_trip_sorts_map_keys_and_exposes_typed_accessors() -> Result<(), String> {
    let record = Value::Map(vec![
        (Value::Text("zeta".to_owned()), Value::Bool(true)),
        (Value::Text("a".to_owned()), Value::UInt(42)),
        (Value::Text("neg".to_owned()), Value::Int(-7)),
        (
            Value::Text("raw".to_owned()),
            Value::Bytes(vec![0xde, 0xad]),
        ),
        (Value::Text("empty".to_owned()), Value::Null),
    ]);

    let bytes = encode_canonical(&record).map_err(|err| err.to_string())?;
    let decoded = decode_canonical(&bytes).map_err(|err| err.to_string())?;

    // Keys must decode in canonical encoded-byte order ("a" < "neg" < "raw" < "zeta" < "empty").
    let entries = decoded
        .as_map()
        .ok_or_else(|| "expected canonical map".to_owned())?;
    let keys: Vec<&str> = entries
        .iter()
        .filter_map(|(key, _)| key.as_text())
        .collect();
    assert_eq!(keys, vec!["a", "neg", "raw", "zeta", "empty"]);

    assert_eq!(decoded.get_text("a").and_then(Value::as_u64), Some(42));
    assert_eq!(decoded.get_text("neg").and_then(Value::as_i64), Some(-7));
    assert_eq!(
        decoded.get_text("zeta").and_then(Value::as_bool),
        Some(true)
    );
    assert_eq!(
        decoded.get_text("raw").and_then(Value::as_bytes),
        Some(&[0xde, 0xad][..])
    );
    assert!(decoded.get_text("empty").is_some_and(Value::is_null));
    Ok(())
}

#[test]
fn strict_decoder_rejects_non_canonical_indefinite_trailing_and_deep_inputs() {
    // Non-shortest form: 0 encoded with 1-byte argument (0x18 0x00).
    assert_eq!(
        decode_canonical(&[0x18, 0x00]),
        Err(CborError::NonShortestForm)
    );
    assert_eq!(CborError::NonShortestForm.code(), "non_shortest_form");

    // Indefinite-length array (0x9f 0xff).
    assert_eq!(
        decode_canonical(&[0x9f, 0xff]),
        Err(CborError::IndefiniteLength)
    );

    // CBOR tag (major 6, 0xc0) is outside the closed value model.
    assert_eq!(
        decode_canonical(&[0xc0, 0x00]),
        Err(CborError::UnsupportedType { byte: 0xc0 })
    );

    // Trailing byte after valid integer 1 (0x01 0x00).
    assert_eq!(
        decode_canonical(&[0x01, 0x00]),
        Err(CborError::TrailingBytes)
    );

    // Out-of-order map keys: { "b": 1, "a": 2 } -> 0xa2 0x61 'b' 0x01 0x61 'a' 0x02.
    assert_eq!(
        decode_canonical(&[0xa2, 0x61, b'b', 0x01, 0x61, b'a', 0x02]),
        Err(CborError::KeysOutOfOrder)
    );

    // Duplicate map keys: { "a": 1, "a": 2 }.
    assert_eq!(
        decode_canonical(&[0xa2, 0x61, b'a', 0x01, 0x61, b'a', 0x02]),
        Err(CborError::DuplicateKey)
    );

    // Nesting beyond MAX_NESTING_DEPTH rejects without stack overflow.
    let mut deep_bytes = vec![0x81; (MAX_NESTING_DEPTH as usize) + 2];
    deep_bytes.push(0xf6);
    assert_eq!(
        decode_canonical(&deep_bytes),
        Err(CborError::TooDeeplyNested)
    );
}

#[test]
fn validate_record_enforces_text_keys_and_critical_fields() {
    let spec = RecordSpec {
        known_fields: &["kind", "author"],
        critical_fields: &["kind", "sig_v2"],
    };
    assert!(spec.is_known("kind"));
    assert!(!spec.is_known("sig_v2"));
    assert!(spec.is_critical("sig_v2"));

    // Unknown non-critical field is tolerated for forward compatibility.
    let ok_record = Value::Map(vec![
        (
            Value::Text("kind".to_owned()),
            Value::Text("note".to_owned()),
        ),
        (Value::Text("future_hint".to_owned()), Value::UInt(1)),
    ]);
    assert_eq!(validate_record(&ok_record, &spec), Ok(()));

    // Unknown critical field rejects.
    let bad_critical = Value::Map(vec![
        (
            Value::Text("kind".to_owned()),
            Value::Text("note".to_owned()),
        ),
        (
            Value::Text("sig_v2".to_owned()),
            Value::Bytes(vec![1, 2, 3]),
        ),
    ]);
    assert_eq!(
        validate_record(&bad_critical, &spec),
        Err(CborError::UnknownCriticalField {
            field: "sig_v2".to_owned(),
        })
    );

    // Non-text key in a record map rejects with NonTextRecordKey.
    let int_key_record = Value::Map(vec![(Value::UInt(1), Value::Bool(true))]);
    assert_eq!(
        validate_record(&int_key_record, &spec),
        Err(CborError::NonTextRecordKey)
    );
}
